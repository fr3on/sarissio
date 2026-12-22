//! `hub`: the models published under huggingface.co/sarissio, and downloading one.
//!
//! Only that account can be downloaded from. The app sends a repository and a file name;
//! the address, size and checksum are asked of Hugging Face here, never taken from the app.
//! A repository holds `.rad` files; its card's `pipeline_tag`, `tags` and `base_model`
//! become the tags shown for the model.

use std::fs;
use std::process::Command;

use sarissio_common::json::Json;
use sarissio_common::jv::{list, n, obj, s, text};

use crate::paths::Paths;
use crate::settings::yaml_value;
use crate::system::{disk, put, read, run_checked, systemctl};
use crate::Result;

const AUTHOR: &str = "sarissio";
const HUB: &str = "https://huggingface.co";
const UNIT: &str = "sarissio-download";
/// Left free on the disk after a download.
const SPARE: u64 = 2_000_000_000;
/// Run in its own unit. Everything it works on arrives as arguments, never in the text.
const FETCH: &str = r#"if curl -fL -C - --retry 5 -sS -o "$2.part" "$1"; then
  if echo "$3  $2.part" | sha256sum -c --status; then
    mv "$2.part" "$2" && echo ok >"$4" && exit 0
  fi
  # All of it arrived and it is wrong: carrying on from it could never succeed.
  rm -f -- "$2.part"
fi
echo failed >"$4""#;

pub fn hub(paths: &Paths, args: &Json) -> Result<Json> {
    match args.get("do").and_then(Json::as_str).unwrap_or("state") {
        "list" => published(paths),
        "download" => download(paths, text(args, "repo"), text(args, "file")),
        "card" => readme(text(args, "repo")),
        "remove" => remove(paths, text(args, "file")),
        "state" => state(paths),
        "cancel" => cancel(paths),
        _ => Err("unknown action".into()),
    }
}

/// A plain file or repository name: nothing that could leave a folder or an address.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['.', '-'])
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Deletes a model file and what was kept beside it. The model the engine is set to stays.
fn remove(paths: &Paths, name: &str) -> Result<Json> {
    if !plain(name) || !name.ends_with(".rad") {
        return Err("That is not a model file.".into());
    }
    let settings = read(&paths.yaml)?;
    // Without knowing which model is loaded, nothing is deleted.
    let loaded = yaml_value(&settings, "model").ok_or("The settings do not say which model is loaded.")?;
    if loaded.rsplit('/').next() == Some(name) {
        return Err("This model is the one in use. Load another one first.".into());
    }
    let asked = fs::read_to_string(paths.data.join("download.json")).unwrap_or_default();
    if Json::parse(&asked).is_some_and(|a| text(&a, "file") == name) && running()? {
        return Err("This model is still downloading.".into());
    }
    let target = paths.engine_dir.join(name);
    fs::remove_file(&target).map_err(|e| format!("Could not remove it: {e}"))?;
    let _ = fs::remove_file(target.with_extension("json"));
    Ok(obj([("removed", Json::Bool(true))]))
}

fn ours(repo: &str) -> bool {
    repo.split_once('/')
        .is_some_and(|(author, name)| author == AUTHOR && plain(name))
}

fn ask(url: &str) -> Result<Json> {
    let done = Command::new("curl")
        .args(["-sfL", "--max-time", "15", url])
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    let answer = done.status.success().then(|| String::from_utf8_lossy(&done.stdout));
    answer
        .and_then(|text| Json::parse(&text))
        .ok_or_else(|| "Hugging Face did not answer.".to_owned())
}

fn items(value: &Json) -> &[Json] {
    match value {
        Json::Array(items) => items,
        _ => &[],
    }
}

/// A model's card as written, for the app to show. Only our own repositories, and only so much.
fn readme(repo: &str) -> Result<Json> {
    if !ours(repo) {
        return Err(format!("Only models under {AUTHOR} can be shown."));
    }
    let done = Command::new("curl")
        .args(["-sfL", "--max-time", "15", "--max-filesize", "200000"])
        .arg(format!("{HUB}/{repo}/raw/main/README.md"))
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !done.status.success() {
        return Err("The model card could not be read.".into());
    }
    let card = String::from_utf8_lossy(&done.stdout);
    Ok(obj([("readme", s(card.as_ref()))]))
}

struct File {
    name: String,
    bytes: u64,
    sha256: String,
}

/// The model files of a repository that can be checked after downloading.
fn files(repo: &str) -> Result<Vec<File>> {
    let tree = ask(&format!("{HUB}/api/models/{repo}/tree/main"))?;
    let found = items(&tree).iter().filter_map(|entry| {
        let name = text(entry, "path");
        let lfs = entry.get("lfs")?;
        let sha256 = text(lfs, "oid");
        let bytes = match lfs.get("size")? {
            Json::Number(size) => size.parse().ok()?,
            _ => return None,
        };
        let sound = sha256.len() == 64 && sha256.chars().all(|c| c.is_ascii_hexdigit());
        (plain(name) && name.ends_with(".rad") && sound).then(|| File {
            name: name.to_owned(),
            bytes,
            sha256: sha256.to_owned(),
        })
    });
    Ok(found.collect())
}

/// What a repository's card says about its model.
fn card(model: &Json) -> Json {
    let tags: Vec<&str> = list(model, "tags").iter().filter_map(Json::as_str).collect();
    let task = text(model, "pipeline_tag");
    // The hub writes `base_model:owner/name`, and `base_model:quantized:owner/name` beside it.
    let base = tags
        .iter()
        .filter_map(|t| t.strip_prefix("base_model:"))
        .find(|t| !t.contains(':'))
        .unwrap_or("");
    obj([
        ("task", s(task)),
        (
            "vision",
            Json::Bool(task == "image-text-to-text" || tags.contains(&"vision")),
        ),
        ("reasoning", Json::Bool(tags.contains(&"reasoning"))),
        ("base", s(base)),
    ])
}

fn models() -> Result<Vec<(String, Json)>> {
    let found = ask(&format!("{HUB}/api/models?author={AUTHOR}&full=true&limit=20"))?;
    Ok(items(&found)
        .iter()
        .filter(|model| ours(text(model, "id")))
        .map(|model| (text(model, "id").to_owned(), card(model)))
        .collect())
}

fn published(paths: &Paths) -> Result<Json> {
    let mut rows = Vec::new();
    for (repo, about) in models()? {
        for file in files(&repo)? {
            let mut row = about.clone();
            row.set("repo", s(repo.as_str()));
            row.set("installed", Json::Bool(paths.engine_dir.join(&file.name).exists()));
            row.set("file", s(file.name));
            row.set("bytes", n(file.bytes));
            rows.push(row);
        }
    }
    Ok(obj([("models", Json::Array(rows))]))
}

fn running() -> Result<bool> {
    let shown = systemctl(&["is-active", UNIT])?;
    Ok(matches!(shown.trim(), "active" | "activating"))
}

fn download(paths: &Paths, repo: &str, name: &str) -> Result<Json> {
    if !ours(repo) {
        return Err(format!("Only models under {AUTHOR} can be downloaded."));
    }
    if running()? {
        return Err("A download is already running.".into());
    }
    let file = files(repo)?
        .into_iter()
        .find(|f| f.name == name)
        .ok_or("That file is not in the repository.")?;
    let target = paths.engine_dir.join(&file.name);
    if target.exists() {
        return Err("A model file with that name is already on the server.".into());
    }
    if let Some(Json::Number(free)) = disk(&paths.engine_dir).get("free") {
        if free
            .parse::<u64>()
            .is_ok_and(|free| free < file.bytes.saturating_add(SPARE))
        {
            return Err("There is not enough free space on the disk.".into());
        }
    }
    let about = models()?.into_iter().find(|m| m.0 == repo).map_or(Json::Null, |m| m.1);
    let mut card = String::new();
    about.write(&mut card);
    put(&target.with_extension("json"), &card)?;

    fs::create_dir_all(&paths.data).map_err(|e| e.to_string())?;
    let mut asked = String::new();
    obj([("file", s(file.name.as_str())), ("bytes", n(file.bytes))]).write(&mut asked);
    put(&paths.data.join("download.json"), &asked)?;
    let state = paths.data.join("download.state");
    put(&state, "running\n")?;
    let unit = format!("--unit={UNIT}");
    let url = format!("{HUB}/{repo}/resolve/main/{}", file.name);
    let (target, result) = (target.display().to_string(), state.display().to_string());
    let args = [
        "--user",
        "--collect",
        "--quiet",
        &unit,
        "bash",
        "-c",
        FETCH,
        "fetch",
        &url,
        &target,
        &file.sha256,
        &result,
    ];
    if let Err(e) = run_checked("systemd-run", &args) {
        put(&state, "failed\n")?;
        return Err(format!("Could not start the download: {e}"));
    }
    Ok(obj([("started", Json::Bool(true))]))
}

/// The download that is running, or how the last one ended.
fn state(paths: &Paths) -> Result<Json> {
    let asked = fs::read_to_string(paths.data.join("download.json")).unwrap_or_default();
    let Some(asked) = Json::parse(&asked) else {
        return Ok(obj([("file", Json::Null)]));
    };
    let name = text(&asked, "file").to_owned();
    let running = running()?;
    let ended = fs::read_to_string(paths.data.join("download.state")).unwrap_or_default();
    let partial = paths.engine_dir.join(format!("{name}.part"));
    let got = fs::metadata(partial).map_or(0, |m| m.len());
    let result = match ended.trim() {
        _ if running => "running",
        "ok" => "ok",
        "stopped" => "stopped",
        _ => "failed",
    };
    Ok(obj([
        ("file", s(name)),
        ("bytes", asked.get("bytes").cloned().unwrap_or(Json::Null)),
        ("got", n(got)),
        ("state", s(result)),
    ]))
}

/// Stops the download; what has arrived is kept, and asking again carries on from there.
fn cancel(paths: &Paths) -> Result<Json> {
    systemctl(&["stop", UNIT])?;
    put(&paths.data.join("download.state"), "stopped\n")?;
    Ok(obj([]))
}
