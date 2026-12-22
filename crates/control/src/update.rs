//! `update`: see whether the server's source has newer commits, and install them.
//!
//! The source is the git checkout `install.sh` last ran from. Nothing the app sends is
//! used as a path, a branch or a command: the checkout's own upstream is the only source.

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

pub fn update(paths: &Paths, args: &Json) -> Result<Json> {
    match args.get("do").and_then(Json::as_str).unwrap_or("state") {
        "state" => state(paths),
        "check" => check(paths),
        "run" => start(paths),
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
    Ok(obj([
        ("version", s(short(&line(&paths.data.join("version"))))),
        ("source", Json::Bool(source(paths).is_some())),
        ("running", Json::Bool(running)),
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

fn start(paths: &Paths) -> Result<Json> {
    if running()? {
        return Err("An update is already running.".into());
    }
    let found = check(paths)?;
    if let Some(why) = found.get("blocked").and_then(Json::as_str) {
        return Err(why.to_owned());
    }
    if found.get("changes") == Some(&Json::Array(Vec::new())) {
        return Err("There is nothing to install.".into());
    }
    if busy(paths) > 0 {
        return Err("The model is answering a request. Try again after.".into());
    }
    if apply_lock(paths)?.try_lock().is_err() {
        return Err("Settings are being applied. Wait for that to finish.".into());
    }
    let script = source(paths)
        .ok_or("The source folder is gone.")?
        .join("deploy/update.sh");
    // Written first, so that the app never reads the last run's result as this one's.
    let _ = fs::write(paths.data.join("update.log"), "");
    crate::system::put(&paths.data.join("update.state"), "running\n")?;
    let unit = format!("--unit={UNIT}");
    let script = script.display().to_string();
    if let Err(e) = run_checked(
        "systemd-run",
        &["--user", "--collect", "--quiet", &unit, "bash", &script],
    ) {
        let _ = fs::write(paths.data.join("update.state"), "failed\n");
        return Err(format!("Could not start the update: {e}"));
    }
    Ok(obj([("started", Json::Bool(true))]))
}
