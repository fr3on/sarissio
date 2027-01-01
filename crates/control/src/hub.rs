//! `hub`: the models published under huggingface.co/sarissio, and downloading one.
//!
//! Only that account can be downloaded from. The app sends a repository and a file name;
//! the address, size and checksum are asked of Hugging Face here, never taken from the app.
//! A repository holds `.rad` files; its card's `pipeline_tag`, `tags` and `base_model`
//! become the tags shown for the model.

use std::fs;
use std::process::Command;
use std::time::Duration;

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
/// A repository with this tag holds a model folder for SGLang, on an NVIDIA card.
const SGLANG_TAG: &str = "sglang";
/// Left free on the disk after a download.
const SPARE: u64 = 2_000_000_000;
/// How long an answer about the published models is used again. Refresh asks sooner.
const KEEP: Duration = Duration::from_secs(3600);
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

/// As `FETCH`, for a model folder: the folder being filled, where it goes, the list of files
/// (checksum or `-`, address, name) and the result file. A file already whole is not asked
/// for again, and the folder gets its real name only when every file is in it.
const FETCH_MODEL: &str = r#"dir=$1 out=$2 list=$3 state=$4; shift 4
while read -r sum url name; do
  if [ "$sum" = - ]; then rm -f -- "$dir/$name"
  elif echo "$sum  $dir/$name" | sha256sum -c --status 2>/dev/null; then continue
  fi
  curl -fL -C - --retry 5 -sS "$@" -o "$dir/$name" "$url" </dev/null || { echo failed >"$state"; exit; }
  if [ "$sum" != - ] && ! echo "$sum  $dir/$name" | sha256sum -c --status; then
    rm -f -- "$dir/$name"; echo failed >"$state"; exit
  fi
done <"$list"
mv -- "$dir" "$out" && echo ok >"$state""#;

pub fn hub(paths: &Paths, args: &Json) -> Result<Json> {
    match args.get("do").and_then(Json::as_str).unwrap_or("state") {
        "list" => published(paths, keep(args)),
        "nvidia" => nvidia(paths, keep(args)),
        "sync" => sync(paths),
        // The catalogue holds Radiance's files, which another engine cannot load. On an NVIDIA
        // server they can still be fetched; the app says they will not run there.
        "download"
            if (crate::settings::external(paths) || crate::sglang::used(paths))
                && !sarissio_common::gpu::nvidia_only() =>
        {
            Err("This server's model engine is not managed by Sarissio.".into())
        }
        "download" => download(paths, text(args, "repo"), text(args, "file")),
        "download-model" => download_model(paths, text(args, "repo")),
        "card" => readme(paths, text(args, "repo"), keep(args)),
        "logo" => logo(paths, text(args, "org")),
        "remove" => remove(paths, text(args, "file")),
        "state" => state(paths),
        "cancel" => cancel(paths),
        _ => Err("unknown action".into()),
    }
}

/// How old a kept answer may be: none at all when the app asks again.
fn keep(args: &Json) -> Duration {
    if matches!(args.get("fresh"), Some(Json::Bool(true))) {
        Duration::ZERO
    } else {
        KEEP
    }
}

/// The answer kept under `name` while it is young enough, otherwise a new one from `get`, which
/// is then kept. When `get` fails the old answer is better than none, unless one was asked for.
fn kept(paths: &Paths, name: &str, age: Duration, get: impl FnOnce() -> Result<String>) -> Result<String> {
    let folder = paths.data.join("hub-cache");
    let file = folder.join(name);
    let old = fs::read_to_string(&file).ok();
    let young = fs::metadata(&file)
        .and_then(|m| m.modified())
        .is_ok_and(|at| at.elapsed().is_ok_and(|since| since < age));
    match old {
        Some(old) if young => Ok(old),
        old => match get() {
            Ok(new) => {
                // Not being able to keep it is no reason to withhold it.
                if fs::create_dir_all(&folder).is_ok() {
                    let _ = put(&file, &new);
                }
                Ok(new)
            }
            Err(e) => old.filter(|_| !age.is_zero()).ok_or(e),
        },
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
    answer.and_then(|text| Json::parse(&text)).ok_or_else(|| {
        if curl_args(paths).is_empty() {
            "Hugging Face did not answer.".to_owned()
        } else {
            "Hugging Face did not answer, or refused the saved token (Settings, Network).".to_owned()
        }
    })
}

/// `ask`, using the answer kept under `name` while it is young enough.
fn ask_kept(paths: &Paths, name: &str, age: Duration, url: &str) -> Result<Json> {
    let text = kept(paths, name, age, || {
        let mut text = String::new();
        ask(paths, url)?.write(&mut text);
        Ok(text)
    })?;
    Json::parse(&text).ok_or_else(|| "Hugging Face did not answer.".to_owned())
}

fn items(value: &Json) -> &[Json] {
    match value {
        Json::Array(items) => items,
        _ => &[],
    }
}

/// A model's card as written, for the app to show. Only our own repositories, and only so much.
fn readme(paths: &Paths, repo: &str, age: Duration) -> Result<Json> {
    if !ours(repo) {
        return Err(format!("Only models under {AUTHOR} can be shown."));
    }
    let name = format!("card-{}", repo.replace('/', "-"));
    let card = kept(paths, &name, age, || {
        let done = Command::new("curl")
            .args(["-sfL", "--max-time", "15", "--max-filesize", "200000"])
            .args(curl_args(paths))
            .arg(format!("{HUB}/{repo}/raw/main/README.md"))
            .output()
            .map_err(|e| format!("curl: {e}"))?;
        if !done.status.success() {
            return Err("The model card could not be read.".into());
        }
        Ok(String::from_utf8_lossy(&done.stdout).into_owned())
    })?;
    Ok(obj([("readme", s(card))]))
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
fn files(paths: &Paths, repo: &str, age: Duration) -> Result<Vec<File>> {
    let name = format!("files-{}", repo.replace('/', "-"));
    let tree = ask_kept(paths, &name, age, &format!("{HUB}/api/models/{repo}/tree/main"))?;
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
        // Hugging Face has no task for these, so our cards say it with a tag.
        (
            "task",
            s(if tags.contains(&"decision-model") {
                "decision"
            } else {
                task
            }),
        ),
        (
            "vision",
            Json::Bool(task == "image-text-to-text" || tags.contains(&"vision")),
        ),
        ("reasoning", Json::Bool(tags.contains(&"reasoning"))),
        ("base", s(base)),
    ])
}

fn models(paths: &Paths, age: Duration) -> Result<Vec<(String, Json)>> {
    let url = format!("{HUB}/api/models?author={AUTHOR}&full=true&limit=100");
    let found = ask_kept(paths, "models", age, &url)?;
    Ok(items(&found)
        .iter()
        .filter(|model| ours(text(model, "id")))
        .map(|model| (text(model, "id").to_owned(), card(model)))
        .collect())
}

/// The card saved beside a model at download time misses what the repository has said since,
/// such as a new tag, so a listing writes it again. The size tells apart two files of one name.
fn refresh_card(paths: &Paths, file: &File, about: &Json) {
    let model = paths.engine_dir.join(&file.name);
    if !fs::metadata(&model).is_ok_and(|m| m.len() == file.bytes) {
        return;
    }
    let mut card = String::new();
    about.write(&mut card);
    let kept = model.with_extension("json");
    if !fs::read_to_string(&kept).is_ok_and(|old| old == card) {
        // Listing must not fail over this: the next one tries again.
        let _ = put(&kept, &card);
    }
}

fn published(paths: &Paths, age: Duration) -> Result<Json> {
    let mut rows = Vec::new();
    for (repo, about) in models(paths, age)? {
        for file in files(paths, &repo, age)? {
            refresh_card(paths, &file, &about);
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

/// Size and context of one of our SGLang models, from what is kept or from Hugging Face.
fn listed(paths: &Paths, repo: &str, age: Duration) -> Result<Json> {
    let short = repo.replace('/', "-");
    let about = ask_kept(
        paths,
        &format!("nv-{short}"),
        age,
        &format!("{HUB}/api/models/{repo}?blobs=true"),
    )?;
    // The weights: the .safetensors files at the top of the repository.
    let bytes: u64 = list(&about, "siblings")
        .iter()
        .filter(|f| {
            let name = text(f, "rfilename");
            name.ends_with(".safetensors") && !name.contains('/')
        })
        .filter_map(|f| number(f.get("size")?))
        .sum();
    let config = ask_kept(
        paths,
        &format!("config-{short}"),
        age,
        &format!("{HUB}/{repo}/raw/main/config.json"),
    )?;
    let context = config
        .get("max_position_embeddings")
        .or_else(|| config.get("text_config")?.get("max_position_embeddings"))
        .and_then(number)
        .unwrap_or(0);
    let mut row = card(&about);
    row.set("repo", s(repo));
    row.set("bytes", n(bytes));
    row.set("context", n(context));
    row.set("fit", crate::fit::of(Some(&config), bytes));
    let there = repo
        .split_once('/')
        .map(|(_, name)| crate::sglang::folder(paths).join(name).join("config.json"));
    row.set("installed", Json::Bool(there.is_some_and(|c| c.is_file())));
    Ok(row)
}

fn number(value: &Json) -> Option<u64> {
    match value {
        Json::Number(digits) => digits.parse().ok(),
        _ => None,
    }
}

/// Our repositories that hold a model for SGLang.
fn sglang_repos(paths: &Paths, age: Duration) -> Result<Vec<String>> {
    let url = format!("{HUB}/api/models?author={AUTHOR}&full=true&limit=100");
    let found = ask_kept(paths, "models", age, &url)?;
    Ok(items(&found)
        .iter()
        .filter(|m| ours(text(m, "id")) && list(m, "tags").iter().any(|t| t.as_str() == Some(SGLANG_TAG)))
        .map(|m| text(m, "id").to_owned())
        .collect())
}

/// The NVIDIA list, and when it was fetched. A model that cannot be asked about and was
/// never saved is left out.
fn nvidia(paths: &Paths, age: Duration) -> Result<Json> {
    let mut rows = Vec::new();
    let mut failed = None;
    for repo in sglang_repos(paths, age)? {
        match listed(paths, &repo, age) {
            Ok(row) => rows.push(row),
            Err(e) => failed = Some(e),
        }
    }
    let saved = fs::metadata(paths.data.join("hub-cache/models"))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
    match failed {
        Some(e) if rows.is_empty() => Err(e),
        _ => Ok(obj([
            ("models", Json::Array(rows)),
            ("saved", saved.map_or(Json::Null, |at| n(at.as_secs()))),
        ])),
    }
}

/// Fetches both lists, the cards and the pictures again, so that they are there without a
/// network. What cannot be fetched keeps what was saved before.
fn sync(paths: &Paths) -> Result<Json> {
    let age = Duration::ZERO;
    let (mut done, mut failed) = (0u64, 0u64);
    let mut count = |ok: bool| if ok { done += 1 } else { failed += 1 };
    let mut repos: Vec<String> = Vec::new();
    match models(paths, age) {
        Ok(ours) => {
            for (repo, _) in ours {
                count(files(paths, &repo, age).is_ok());
                repos.push(repo);
            }
        }
        Err(_) => count(false),
    }
    for repo in sglang_repos(paths, Duration::from_secs(60)).unwrap_or_default() {
        count(listed(paths, &repo, age).is_ok());
    }
    for repo in repos {
        count(readme(paths, &repo, age).is_ok());
        if let Some((org, _)) = repo.split_once('/') {
            // Kept once; not every account has a picture.
            let _ = logo(paths, org);
        }
    }
    if done == 0 {
        return Err("Hugging Face did not answer; what was saved before is kept.".into());
    }
    Ok(obj([("saved", n(done)), ("failed", n(failed))]))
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
    let file = files(paths, repo, Duration::ZERO)?
        .into_iter()
        .find(|f| f.name == name)
        .ok_or("That file is not in the repository.")?;
    fs::create_dir_all(&paths.engine_dir).map_err(|e| e.to_string())?;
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
    let about = models(paths, Duration::ZERO)?
        .into_iter()
        .find(|m| m.0 == repo)
        .map_or(Json::Null, |m| m.1);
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

/// Fetches one of our SGLang repositories into the models folder, in the download's unit.
fn download_model(paths: &Paths, repo: &str) -> Result<Json> {
    let name = repo.split_once('/').filter(|_| ours(repo)).map(|(_, name)| name);
    let name = name.ok_or_else(|| format!("Only models under {AUTHOR} can be downloaded."))?;
    if running()? {
        return Err("A download is already running.".into());
    }
    if !sglang_repos(paths, Duration::ZERO)?.iter().any(|r| r == repo) {
        return Err("That is not one of our SGLang models.".into());
    }
    let models = crate::sglang::folder(paths);
    let target = models.join(name);
    if target.exists() {
        return Err("A model folder with that name is already on the server.".into());
    }
    let tree = ask(paths, &format!("{HUB}/api/models/{repo}/tree/main"))?;
    let (mut wanted, mut bytes) = (String::new(), 0u64);
    // The files at the top of the repository; a model folder for SGLang has no others.
    for entry in items(&tree) {
        let file = text(entry, "path");
        if text(entry, "type") != "file" || !plain(file) {
            continue;
        }
        let sum = entry.get("lfs").map_or("", |lfs| text(lfs, "oid"));
        let sum = if sum.len() == 64 && sum.chars().all(|c| c.is_ascii_hexdigit()) {
            sum
        } else {
            "-"
        };
        bytes += entry.get("size").and_then(number).unwrap_or(0);
        wanted.push_str(&format!("{sum} {HUB}/{repo}/resolve/main/{file} {file}\n"));
    }
    if !wanted.contains(" config.json\n") {
        return Err("That repository holds no model folder.".into());
    }
    // A name starting with a dot is not counted as a model, so a half one is never loaded.
    let partial = models.join(format!(".{name}.part"));
    fs::create_dir_all(&partial).map_err(|e| e.to_string())?;
    if let Some(Json::Number(free)) = disk(&models).get("free") {
        let needed = bytes.saturating_sub(held(&partial)).saturating_add(SPARE);
        if free.parse::<u64>().is_ok_and(|free| free < needed) {
            return Err("There is not enough free space on the disk.".into());
        }
    }
    fs::create_dir_all(&paths.data).map_err(|e| e.to_string())?;
    let list = paths.data.join("download.list");
    put(&list, &wanted)?;
    let mut asked = String::new();
    obj([("file", s(name)), ("bytes", n(bytes)), ("folder", Json::Bool(true))]).write(&mut asked);
    put(&paths.data.join("download.json"), &asked)?;
    let state = paths.data.join("download.state");
    put(&state, "running\n")?;
    let unit = format!("--unit={UNIT}");
    let (partial, target) = (partial.display().to_string(), target.display().to_string());
    let (list, result) = (list.display().to_string(), state.display().to_string());
    let mut args = vec![
        "--user",
        "--collect",
        "--quiet",
        &unit,
        "bash",
        "-c",
        FETCH_MODEL,
        "fetch",
        &partial,
        &target,
        &list,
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

/// The bytes in the files of a folder.
fn held(folder: &std::path::Path) -> u64 {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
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
    let got = if matches!(asked.get("folder"), Some(Json::Bool(true))) {
        let models = crate::sglang::folder(paths);
        // Under its real name once it is whole.
        held(&models.join(format!(".{name}.part"))).max(held(&models.join(&name)))
    } else {
        fs::metadata(partial).map_or(0, |m| m.len())
    };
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
    use std::time::Duration;

    use super::{base64, card, kept, refresh_card, File, Json, KEEP};
    use crate::paths::Paths;

    #[test]
    fn a_kept_answer_is_used_again_until_a_new_one_is_asked_for() {
        let data = std::env::temp_dir().join(format!("sarissio-hub-cache-{}", std::process::id()));
        let paths = Paths {
            data: data.clone(),
            ..Paths::new()
        };
        let says = |text: &str| {
            let text = text.to_owned();
            move || Ok(text)
        };
        let down = || Err("down".into());
        let ask = |age, get: Box<dyn FnOnce() -> crate::Result<String>>| kept(&paths, "x", age, get);

        assert_eq!(ask(KEEP, Box::new(says("one"))).unwrap(), "one");
        assert_eq!(ask(KEEP, Box::new(says("two"))).unwrap(), "one");
        assert_eq!(ask(Duration::ZERO, Box::new(says("two"))).unwrap(), "two");
        // Too old and unreachable: the old one. Asked again and unreachable: say so.
        assert_eq!(ask(Duration::from_nanos(1), Box::new(down)).unwrap(), "two");
        assert!(ask(Duration::ZERO, Box::new(down)).is_err());
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_downloaded_model_gets_the_card_its_repository_has_now() {
        let folder = std::env::temp_dir().join(format!("sarissio-hub-card-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let paths = Paths {
            engine_dir: folder.clone(),
            ..Paths::new()
        };
        let model = folder.join("d.rad");
        std::fs::write(&model, "1234").unwrap();
        std::fs::write(folder.join("d.json"), r#"{"task":"text-generation"}"#).unwrap();
        let about = card(&Json::parse(r#"{"tags":["decision-model"]}"#).unwrap());
        let file = |name: &str, bytes| File {
            name: name.to_owned(),
            bytes,
            sha256: String::new(),
        };

        // Another file of the same name, and a model that is not here, change nothing.
        refresh_card(&paths, &file("d.rad", 5), &about);
        refresh_card(&paths, &file("e.rad", 4), &about);
        assert!(!folder.join("e.json").exists());
        assert!(!crate::engine::decides(&paths, "d.rad"));

        refresh_card(&paths, &file("d.rad", 4), &about);
        assert!(crate::engine::decides(&paths, "d.rad"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_model_folder_gets_its_name_only_when_every_file_is_right() {
        let root = std::env::temp_dir().join(format!("sarissio-hub-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("part")).unwrap();
        std::fs::write(root.join("source"), "hello").unwrap();
        // The script is run as the unit runs it, fetching from a file.
        let fetch = |sum: &str| {
            let list = format!("{sum} file://{} weights\n", root.join("source").display());
            std::fs::write(root.join("list"), list).unwrap();
            std::process::Command::new("bash")
                .args(["-c", super::FETCH_MODEL, "fetch"])
                .args(["part", "whole", "list", "state"].map(|f| root.join(f)))
                .status()
                .unwrap();
            std::fs::read_to_string(root.join("state")).unwrap()
        };
        // The servers have GNU's sha256sum; a Mac's takes other options.
        let version = std::process::Command::new("sha256sum").arg("--version").output();
        if !version.is_ok_and(|v| String::from_utf8_lossy(&v.stdout).contains("GNU")) {
            return;
        }
        assert_eq!(fetch(&"0".repeat(64)), "failed\n");
        assert!(!root.join("whole").exists() && !root.join("part/weights").exists());
        assert_eq!(
            fetch("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"),
            "ok\n"
        );
        assert_eq!(std::fs::read_to_string(root.join("whole/weights")).unwrap(), "hello");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_card_tagged_decision_model_is_one() {
        let model = Json::parse(r#"{"tags":["rad","decision-model"]}"#).unwrap();
        assert_eq!(card(&model).get("task").and_then(Json::as_str), Some("decision"));
    }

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
