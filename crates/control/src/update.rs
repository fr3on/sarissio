//! `update`: see whether there is something newer, and install it.
//!
//! A server installed from a git checkout follows that checkout's upstream; any other
//! follows the published releases. Nothing the app sends is used as a path, a branch, a
//! version or a command.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj, s};

use crate::apply::apply_lock;
use crate::engine::busy;
use crate::paths::Paths;
use crate::system::{run_checked, systemctl};
use crate::Result;

/// The unit the installer runs in, so that restarting the web app does not end it.
const UNIT: &str = "sarissio-update";
const LOG_LINES: usize = 40;
const SGLANG_LATEST: &str = "https://pypi.org/pypi/sglang/json";
const SGLANG_RELEASES: &str = "https://api.github.com/repos/sgl-project/sglang/releases?per_page=5";
const SGLANG_SCRIPT: &str = include_str!("../../../deploy/sglang-update.sh");
const LATEST: &str = "https://api.github.com/repos/fr3on/sarissio/releases/latest";
const RELEASES: &str = "https://api.github.com/repos/fr3on/sarissio/releases?per_page=5";

pub fn update(paths: &Paths, args: &Json) -> Result<Json> {
    match args.get("do").and_then(Json::as_str).unwrap_or("state") {
        "state" => state(paths),
        "check" if source(paths).is_some() => check(paths),
        "check" => check_release(paths),
        "run" => start(paths),
        "changes" => Ok(changelog(paths)),
        "engine-check" if crate::sglang::used(paths) => check_sglang(paths),
        "engine-check" => check_engine(paths),
        "engine-run" if crate::sglang::used(paths) => start_sglang(paths),
        "engine-run" => start_engine(paths),
        // Asked by the updater once a version is installed. Only a version names it: the
        // program is one this updater put there.
        "engine-switch" => {
            let version = args.get("version").and_then(Json::as_str).unwrap_or_default();
            numbers(&format!("v{version}")).ok_or("no such version")?;
            let python = paths.data.join("sglang").join(version).join("bin/python");
            if !python.is_file() {
                return Err("that version is not installed".into());
            }
            let _lock = apply_lock(paths)?;
            _lock.lock().map_err(|e| format!("lock: {e}"))?;
            let python = python.display().to_string();
            if !crate::sglang::used(paths) {
                // Installed to be used later: only noted.
                crate::sglang::keep_python(&crate::engines::set_aside(paths), &python)?;
                return Ok(obj([("restarted_engine", Json::Bool(false))]));
            }
            let done = crate::sglang::switch(paths, python)?;
            if done.get("restored").is_some() {
                return Err("The model did not answer with the new version; the old one is back.".into());
            }
            Ok(done)
        }
        _ => Err("unknown action".into()),
    }
}

fn line(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default().trim().to_owned()
}

fn short(commit: &str) -> &str {
    commit.get(..8).unwrap_or(commit)
}

/// The checkout `install.sh` recorded, if it is still there.
fn source(paths: &Paths) -> Option<PathBuf> {
    let folder = PathBuf::from(line(&paths.data.join("checkout")));
    folder.join(".git").exists().then_some(folder)
}

fn age(path: &Path) -> Option<u64> {
    let written = fs::metadata(path).and_then(|m| m.modified()).ok()?;
    written.elapsed().ok().map(|d| d.as_secs())
}

fn running() -> Result<bool> {
    let shown = systemctl(&["is-active", UNIT])?;
    Ok(matches!(shown.trim(), "active" | "activating"))
}

fn state(paths: &Paths) -> Result<Json> {
    let running = running()?;
    let last = match line(&paths.data.join("update.state")).as_str() {
        "" => Json::Null,
        "ok" => s("ok"),
        // "running" with no unit left means it was cut off.
        "running" if running => Json::Null,
        _ => s("failed"),
    };
    let log = fs::read_to_string(paths.data.join("update.log")).unwrap_or_default();
    let lines: Vec<&str> = log.lines().collect();
    let tail = &lines[lines.len().saturating_sub(LOG_LINES)..];
    let version = line(&paths.data.join("version"));
    let shown = if numbers(&version).is_some() {
        &version
    } else {
        short(&version)
    };
    Ok(obj([
        ("version", s(shown)),
        // The number this program was built with: a commit alone does not say which version it follows.
        ("app", s(concat!("v", env!("CARGO_PKG_VERSION")))),
        (
            "engine",
            if crate::sglang::used(paths) {
                crate::sglang::version(paths)
            } else {
                engine_version(paths)
            }
            .map_or(Json::Null, s),
        ),
        ("channel", s(if source(paths).is_some() { "git" } else { "release" })),
        ("running", Json::Bool(running)),
        // How long this run has taken: `update.state` is written as it starts.
        (
            "seconds",
            running
                .then(|| age(&paths.data.join("update.state")))
                .flatten()
                .map_or(Json::Null, n),
        ),
        (
            "lastBuild",
            line(&paths.data.join("radiance-build.seconds"))
                .parse::<u64>()
                .map_or(Json::Null, n),
        ),
        ("last", last),
        ("log", Json::Array(tail.iter().map(|l| s(*l)).collect())),
    ]))
}

/// git in the checkout, never waiting for a password.
fn git(folder: &Path, args: &[&str]) -> Result<(bool, String)> {
    let mut command = Command::new("git");
    command.arg("-C").arg(folder).args(args).env("GIT_TERMINAL_PROMPT", "0");
    // A checkout may name its own ssh command (a deploy key): that one is left alone.
    let own = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["config", "core.sshCommand"])
        .output()
        .is_ok_and(|o| o.status.success());
    if !own && env::var_os("GIT_SSH_COMMAND").is_none() {
        command.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes -o ConnectTimeout=8");
    }
    let done = command.output().map_err(|e| format!("git: {e}"))?;
    let text = if done.status.success() {
        &done.stdout
    } else {
        &done.stderr
    };
    Ok((done.status.success(), String::from_utf8_lossy(text).trim().to_owned()))
}

fn installed(program: &str) -> bool {
    let home = PathBuf::from(env::var("HOME").unwrap_or_default());
    env::var_os("PATH")
        .is_some_and(|path| env::split_paths(&path).any(|folder| folder.join(program).is_file()))
        // install.sh looks here too.
        || home.join(".cargo/bin").join(program).is_file()
}

/// What is new upstream, and what stands in the way of installing it.
fn check(paths: &Paths) -> Result<Json> {
    let folder = source(paths).ok_or("This server was not installed from a git checkout.")?;
    let (fetched, said) = git(&folder, &["fetch", "--quiet"])?;
    if !fetched {
        let why = said.lines().next().unwrap_or("it failed");
        return Err(format!("Cannot fetch updates: {why}"));
    }
    let version = line(&paths.data.join("version"));
    let known = !version.is_empty() && git(&folder, &["cat-file", "-e", &format!("{version}^{{commit}}")])?.0;
    let from = if known { version.as_str() } else { "HEAD" };
    let (listed, log) = git(&folder, &["log", "--format=%h %s", &format!("{from}..@{{u}}")])?;
    if !listed {
        return Err("The source folder's branch follows no other branch.".into());
    }
    let changes: Vec<&str> = log.lines().collect();
    let blocked = if !git(&folder, &["status", "--porcelain", "--untracked-files=no"])?
        .1
        .is_empty()
    {
        Some("The source folder on the server has local changes.")
    } else if !git(&folder, &["merge-base", "--is-ancestor", "HEAD", "@{u}"])?.0 {
        Some("The source folder has commits of its own.")
    } else if !installed("npm") {
        Some("npm is not installed on the server, so the new page cannot be built.")
    } else {
        None
    };
    Ok(obj([
        ("behind", n(changes.len())),
        ("changes", Json::Array(changes.iter().take(20).map(|c| s(*c)).collect())),
        ("blocked", blocked.map_or(Json::Null, s)),
    ]))
}

/// `v1.2.3` as numbers; anything else is not a release.
fn numbers(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.strip_prefix('v')?.split('.').map(|p| p.parse::<u32>().ok());
    let found = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(found)
}

/// The newest published release, and whether it is newer than what runs here.
fn check_release(paths: &Paths) -> Result<Json> {
    let done = Command::new("curl")
        // GitHub sometimes does not answer the first time.
        .args(["-fsS", "-m", "10", "--connect-timeout", "5", "--retry", "2"])
        .args(["-H", "User-Agent: sarissio", LATEST])
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !done.status.success() {
        let said = String::from_utf8_lossy(&done.stderr);
        let why = said.lines().next().unwrap_or("it failed");
        return Err(format!("Cannot read the latest release: {why}"));
    }
    let release = Json::parse(&String::from_utf8_lossy(&done.stdout));
    let field = |name| release.as_ref().and_then(|r| r.get(name)).and_then(Json::as_str);
    let tag = field("tag_name").unwrap_or_default();
    let found = numbers(tag).ok_or("The latest release has no version number.")?;
    // A copy with no release number is older than any release.
    let newer = numbers(&line(&paths.data.join("version"))).is_none_or(|here| found > here);
    let notes = field("body").unwrap_or_default();
    let notes = notes.lines().map(str::trim).filter(|l| newer && !l.is_empty());
    let blocked = (!paths.data.join("update-release.sh").is_file())
        .then(|| s("Install a release by hand once; after that the app can update itself."));
    Ok(obj([
        ("behind", n(usize::from(newer))),
        ("latest", s(tag)),
        ("changes", Json::Array(notes.take(20).map(s).collect())),
        ("blocked", blocked.unwrap_or(Json::Null)),
    ]))
}

/// The notes of the last releases of Sarissio.
fn releases(address: &str) -> Option<Json> {
    let done = Command::new("curl")
        .args(["-fsS", "-m", "20", "-H", "User-Agent: sarissio", address])
        .output()
        .ok()?;
    let Json::Array(found) = Json::parse(&String::from_utf8_lossy(&done.stdout))? else {
        return None;
    };
    let one = |r: &Json| {
        let field = |name| r.get(name).and_then(Json::as_str).unwrap_or_default();
        let date = field("published_at").get(..10).unwrap_or_default();
        let lines = field("body").lines().map(str::trim).filter(|l| !l.is_empty()).take(30);
        obj([
            ("tag", s(field("tag_name"))),
            ("date", s(date)),
            ("lines", Json::Array(lines.map(s).collect())),
        ])
    };
    Some(Json::Array(found.iter().map(one).collect()))
}

/// Radiance tags releases but writes no notes, so the versions are named and the
/// difference is left to its own site to show.
fn engine_changes(paths: &Paths) -> Option<Json> {
    let folder = radiance(paths);
    let here = engine_version(paths)?;
    let here = here.split('-').next().unwrap_or_default();
    let (listed, said) = git(&folder, &["ls-remote", "--tags", "--refs", "origin"]).ok()?;
    let newer = newer_than(&said, numbers(here)?);
    let (_, origin) = git(&folder, &["remote", "get-url", "origin"]).ok()?;
    let site = origin.strip_suffix(".git").unwrap_or(&origin);
    let link = newer
        .first()
        .filter(|_| listed && site.starts_with("https://"))
        .map(|latest| format!("{site}/compare/{here}...{latest}"));
    Some(obj([
        ("installed", s(here)),
        ("newer", Json::Array(newer.iter().map(|t| s(*t)).collect())),
        ("link", link.map_or(Json::Null, s)),
    ]))
}

/// The release tags past this one, newest first.
fn newer_than(listed: &str, here: [u32; 3]) -> Vec<&str> {
    let mut found: Vec<_> = listed
        .lines()
        .filter_map(|l| l.split_once("refs/tags/"))
        .filter_map(|(_, tag)| Some((numbers(tag)?, tag)))
        .filter(|(version, _)| *version > here)
        .collect();
    found.sort_unstable_by(|a, b| b.cmp(a));
    found.into_iter().map(|(_, tag)| tag).collect()
}

fn changelog(paths: &Paths) -> Json {
    obj([
        ("sarissio", releases(RELEASES).unwrap_or(Json::Null)),
        (
            "radiance",
            if crate::sglang::used(paths) {
                Json::Null
            } else {
                engine_changes(paths).unwrap_or(Json::Null)
            },
        ),
        (
            "sglang",
            if crate::sglang::used(paths) {
                releases(SGLANG_RELEASES).unwrap_or(Json::Null)
            } else {
                Json::Null
            },
        ),
    ])
}

/// The Radiance checkout in use: the last one switched to, or the one installed by hand.
fn radiance(paths: &Paths) -> PathBuf {
    match line(&paths.data.join("radiance-active")) {
        folder if folder.is_empty() => paths.engine_dir.join("radiance"),
        folder => PathBuf::from(folder),
    }
}

pub fn radiance_version(paths: &Paths) -> Option<String> {
    engine_version(paths).or_else(|| built_version(paths))
}

/// A build from a source archive has no tags to describe, but its CMake cache says.
fn built_version(paths: &Paths) -> Option<String> {
    let cache = fs::read_to_string(radiance(paths).join("build/CMakeCache.txt")).ok()?;
    let version = cache
        .lines()
        .find_map(|l| l.strip_prefix("CMAKE_PROJECT_VERSION:STATIC="))?;
    Some(format!("v{version}"))
}

fn engine_version(paths: &Paths) -> Option<String> {
    let (ok, tag) = git(&radiance(paths), &["describe", "--tags", "--match", "v*"]).ok()?;
    ok.then_some(tag)
}

/// The highest release tag in `git ls-remote --tags` output.
fn newest(listed: &str) -> Option<([u32; 3], &str)> {
    listed
        .lines()
        .filter_map(|l| l.split_once("refs/tags/"))
        .filter_map(|(_, tag)| Some((numbers(tag)?, tag)))
        .max()
}

/// The newest SGLang on PyPI.
fn check_sglang(paths: &Paths) -> Result<Json> {
    let here = crate::sglang::version(paths).ok_or("Cannot tell which SGLang is installed.")?;
    let tag = latest_sglang()?;
    let new = numbers(&tag).ok_or("SGLang's latest release has no plain version number.")?;
    let behind = numbers(&format!("v{here}")).is_none_or(|here| new > here);
    Ok(obj([
        ("behind", n(usize::from(behind))),
        ("latest", s(tag)),
        ("changes", Json::Array(Vec::new())),
        ("blocked", Json::Null),
    ]))
}

fn latest_sglang() -> Result<String> {
    let done = Command::new("curl")
        .args([
            "-fsS",
            "-m",
            "20",
            "--retry",
            "2",
            "-H",
            "User-Agent: sarissio",
            SGLANG_LATEST,
        ])
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    let found = Json::parse(&String::from_utf8_lossy(&done.stdout));
    let latest = found
        .as_ref()
        .and_then(|f| f.get("info"))
        .and_then(|i| i.get("version"))
        .and_then(Json::as_str)
        .ok_or("Cannot read SGLang's latest release.")?;
    let tag = format!("v{latest}");
    numbers(&tag).ok_or("SGLang's latest release has no plain version number.")?;
    Ok(tag)
}

fn start_sglang(paths: &Paths) -> Result<Json> {
    if running()? {
        return Err("An update is already running.".into());
    }
    let found = check_sglang(paths)?;
    if found.get("behind") == Some(&n(0)) {
        return Err("There is nothing to install.".into());
    }
    let tag = found.get("latest").and_then(Json::as_str).ok_or("No release found.")?;
    run_sglang(paths, tag)
}

/// The first install: the newest release, into a folder of its own.
pub fn install_sglang(paths: &Paths) -> Result<Json> {
    if running()? {
        return Err("An update is already running.".into());
    }
    run_sglang(paths, &latest_sglang()?)
}

fn run_sglang(paths: &Paths, tag: &str) -> Result<Json> {
    let script = paths.data.join("sglang-update.sh");
    crate::system::put(&script, SGLANG_SCRIPT)?;
    launch(paths, &script, Some(tag))
}

/// The newest Radiance release, and what stands in the way of building it.
fn check_engine(paths: &Paths) -> Result<Json> {
    let folder = radiance(paths);
    if !folder.join(".git").exists() {
        return Err("Radiance here is not a git checkout, so it cannot be updated from the app.".into());
    }
    let (listed, said) = git(&folder, &["ls-remote", "--tags", "--refs", "origin"])?;
    if !listed {
        let why = said.lines().next().unwrap_or("it failed");
        return Err(format!("Cannot read Radiance's releases: {why}"));
    }
    let (found, tag) = newest(&said).ok_or("Radiance has no release tags.")?;
    // `v2.12.0-3-gabc1234` is three commits past v2.12.0.
    let here = engine_version(paths).and_then(|v| numbers(v.split('-').next().unwrap_or_default()));
    let missing = ["cmake", "ninja", "flock"].into_iter().find(|p| !installed(p));
    let blocked = if let Some(program) = missing {
        Some(format!(
            "{program} is not installed on the server, so Radiance cannot be built."
        ))
    } else if !paths.data.join("radiance-update.sh").is_file() {
        Some("Run install.sh once to add the engine updater.".into())
    } else {
        None
    };
    Ok(obj([
        ("behind", n(usize::from(here.is_none_or(|here| found > here)))),
        ("latest", s(tag)),
        ("changes", Json::Array(Vec::new())),
        ("blocked", blocked.map_or(Json::Null, s)),
    ]))
}

fn start_engine(paths: &Paths) -> Result<Json> {
    if running()? {
        return Err("An update is already running.".into());
    }
    let found = check_engine(paths)?;
    if let Some(why) = found.get("blocked").and_then(Json::as_str) {
        return Err(why.to_owned());
    }
    if found.get("behind") == Some(&n(0)) {
        return Err("There is nothing to install.".into());
    }
    let tag = found.get("latest").and_then(Json::as_str).ok_or("No release found.")?;
    launch(paths, &paths.data.join("radiance-update.sh"), Some(tag))
}

fn start(paths: &Paths) -> Result<Json> {
    if running()? {
        return Err("An update is already running.".into());
    }
    let checkout = source(paths);
    let found = match checkout {
        Some(_) => check(paths)?,
        None => check_release(paths)?,
    };
    if let Some(why) = found.get("blocked").and_then(Json::as_str) {
        return Err(why.to_owned());
    }
    if found.get("behind") == Some(&n(0)) {
        return Err("There is nothing to install.".into());
    }
    if busy(paths) > 0 {
        return Err("The model is answering a request. Try again after.".into());
    }
    if apply_lock(paths)?.try_lock().is_err() {
        return Err("Settings are being applied. Wait for that to finish.".into());
    }
    // A release is named only by a tag that was checked to be three numbers.
    let (script, tag) = match checkout {
        Some(folder) => (folder.join("deploy/update.sh"), None),
        None => (
            paths.data.join("update-release.sh"),
            found.get("latest").and_then(Json::as_str),
        ),
    };
    launch(paths, &script, tag)
}

/// Run an updater in its own unit.
fn launch(paths: &Paths, script: &Path, tag: Option<&str>) -> Result<Json> {
    // Written first, so that the app never reads the last run's result as this one's.
    let _ = fs::write(paths.data.join("update.log"), "");
    crate::system::put(&paths.data.join("update.state"), "running\n")?;
    let unit = format!("--unit={UNIT}");
    let script = script.display().to_string();
    let mut run = vec!["--user", "--collect", "--quiet", &unit, "bash", &script];
    run.extend(tag);
    if let Err(e) = run_checked("systemd-run", &run) {
        let _ = fs::write(paths.data.join("update.state"), "failed\n");
        return Err(format!("Could not start the update: {e}"));
    }
    Ok(obj([("started", Json::Bool(true))]))
}

#[cfg(test)]
mod tests {
    use super::{newer_than, newest, radiance_version, Paths};

    #[test]
    fn a_build_without_git_tags_gives_the_version_it_was_built_as() {
        let folder = std::env::temp_dir().join(format!("sarissio-built-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("radiance/build")).unwrap();
        let cache = "CMAKE_PROJECT_VERSION:STATIC=2.14.0\n";
        std::fs::write(folder.join("radiance/build/CMakeCache.txt"), cache).unwrap();
        let paths = Paths {
            engine_dir: folder.clone(),
            data: folder.clone(),
            ..Paths::new()
        };
        assert_eq!(radiance_version(&paths).as_deref(), Some("v2.14.0"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_newest_release_is_picked_by_number() {
        let listed = "a\trefs/tags/v2.9.0\nb\trefs/tags/v2.13.0\nc\trefs/tags/v2.14.0-rc1\nd\trefs/tags/nightly";
        assert_eq!(newest(listed), Some(([2, 13, 0], "v2.13.0")));
        assert_eq!(newest(""), None);
        assert_eq!(newer_than(listed, [2, 9, 0]), ["v2.13.0"]);
        assert!(newer_than(listed, [2, 13, 0]).is_empty());
    }
}
