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
use crate::token::curl_args;
use crate::Result;

const AUTHOR: &str = "sarissio";
const HUB: &str = "https://huggingface.co";
const UNIT: &str = "sarissio-download";
/// Left free on the disk after a download.
const SPARE: u64 = 2_000_000_000;
/// Run in its own unit. Everything it works on arrives as arguments, never in the text.
/// Run in its own unit. Everything it works on arrives as arguments, never in the text:
/// address, file, checksum, result file, then anything more for curl. systemd-run fills in
/// `${name}` in what it is given before bash sees it, so no braces are used.
const FETCH: &str = r#"url=$1 out=$2 sum=$3 state=$4; shift 4
if curl -fL -C - --retry 5 -sS "$@" -o "$out.part" "$url"; then
  if echo "$sum  $out.part" | sha256sum -c --status; then
    mv "$out.part" "$out" && echo ok >"$state" && exit 0
  fi
  # All of it arrived and it is wrong: carrying on from it could never succeed.
  rm -f -- "$out.part"
fi
echo failed >"$state""#;

pub fn hub(paths: &Paths, args: &Json) -> Result<Json> {
    match args.get("do").and_then(Json::as_str).unwrap_or("state") {
        "list" => published(paths),
        "download" => download(paths, text(args, "repo"), text(args, "file")),
        "card" => readme(paths, text(args, "repo")),
        "logo" => logo(paths, text(args, "org")),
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

/// A question to huggingface.co, with the user's token when there is one.
fn ask(paths: &Paths, url: &str) -> Result<Json> {
    let done = Command::new("curl")
        .args(["-sfL", "--max-time", "15", url])
        .args(curl_args(paths))
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    let answer = done.status.success().then(|| String::from_utf8_lossy(&done.stdout));
    answer
        .and_then(|text| Json::parse(&text))
        .ok_or_else(|| {
            if curl_args(paths).is_empty() {
                "Hugging Face did not answer.".to_owned()
            } else {
                "Hugging Face did not answer, or refused the saved token (Settings, Network).".to_owned()
            }
        })
}

fn items(value: &Json) -> &[Json] {
    match value {
        Json::Array(items) => items,
        _ => &[],
    }
}

/// A model's card as written, for the app to show. Only our own repositories, and only so much.
fn readme(paths: &Paths, repo: &str) -> Result<Json> {
    if !ours(repo) {
        return Err(format!("Only models under {AUTHOR} can be shown."));
    }
    let done = Command::new("curl")
        .args(["-sfL", "--max-time", "15", "--max-filesize", "200000"])
        .args(curl_args(paths))
        .arg(format!("{HUB}/{repo}/raw/main/README.md"))
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !done.status.success() {
        return Err("The model card could not be read.".into());
    }
    let card = String::from_utf8_lossy(&done.stdout);
    Ok(obj([("readme", s(card.as_ref()))]))
}

/// Where Hugging Face keeps account pictures; nothing is fetched from anywhere else.
const AVATARS: &str = "https://cdn-avatars.huggingface.co/";
const LOGO_LIMIT: usize = 500_000;

/// The picture of the account a base model comes from, as a `data:` address: the app's pages
/// load nothing from other sites. Fetched once and kept.
fn logo(paths: &Paths, org: &str) -> Result<Json> {
    if !plain(org) {
        return Err("That is not an account name.".into());
    }
    let folder = paths.data.join("logos");
    let kept = folder.join(org);
    let src = match fs::read_to_string(&kept) {
        Ok(src) => src,
        Err(_) => {
            let about = ask(paths, &format!("{HUB}/api/organizations/{org}/overview"))?;
            let url = text(&about, "avatarUrl");
            if !url.starts_with(AVATARS) {
                return Err("That account has no picture.".into());
            }
            let done = Command::new("curl")
                .args([
                    "-sf",
                    "--max-time",
                    "15",
                    "--max-filesize",
                    &LOGO_LIMIT.to_string(),
                    url,
                ])
                .output()
                .map_err(|e| format!("curl: {e}"))?;
            let bytes = done.stdout;
            let kind = match bytes.get(..4) {
                Some([0x89, b'P', b'N', b'G']) => "image/png",
                Some([0xff, 0xd8, ..]) => "image/jpeg",
                Some(b"RIFF") => "image/webp",
                _ => return Err("The picture could not be read.".into()),
            };
            if !done.status.success() || bytes.len() > LOGO_LIMIT {
                return Err("The picture could not be read.".into());
            }
            let src = format!("data:{kind};base64,{}", base64(&bytes));
            fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            put(&kept, &src)?;
            src
        }
    };
    Ok(obj([("src", s(src))]))
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                ABC[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

struct File {
    name: String,
    bytes: u64,
    sha256: String,
}

/// The model files of a repository that can be checked after downloading.
fn files(paths: &Paths, repo: &str) -> Result<Vec<File>> {
    let tree = ask(paths, &format!("{HUB}/api/models/{repo}/tree/main"))?;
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

fn models(paths: &Paths) -> Result<Vec<(String, Json)>> {
    let found = ask(paths, &format!("{HUB}/api/models?author={AUTHOR}&full=true&limit=20"))?;
    Ok(items(&found)
        .iter()
        .filter(|model| ours(text(model, "id")))
        .map(|model| (text(model, "id").to_owned(), card(model)))
        .collect())
}

fn published(paths: &Paths) -> Result<Json> {
    let mut rows = Vec::new();
    for (repo, about) in models(paths)? {
        for file in files(paths, &repo)? {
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
    let file = files(paths, repo)?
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
    let about = models(paths)?.into_iter().find(|m| m.0 == repo).map_or(Json::Null, |m| m.1);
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
    let mut args = vec![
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
    let header = curl_args(paths);
    args.extend(header.iter().map(String::as_str));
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

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_pads_the_end() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
    }
}
