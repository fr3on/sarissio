//! The system's own tools: systemd, the disk, files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj};

use crate::Result;

pub fn run(program: &str, args: &[&str]) -> Result<String> {
    let done = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    Ok(String::from_utf8_lossy(&done.stdout).into_owned())
}

/// Like `run`, but a program that fails is an error, told in its last words.
pub fn run_checked(program: &str, args: &[&str]) -> Result<()> {
    let done = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if done.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&done.stderr);
    Err(said.trim().lines().last().unwrap_or("it failed").to_owned())
}

pub fn systemctl(args: &[&str]) -> Result<String> {
    run("systemctl", &[&["--user"], args].concat())
}

pub struct Service {
    pub state: String,
    pub boot: bool,
    pub since: String,
    pub restarts: String,
}

pub fn service(unit: &str) -> Result<Service> {
    let shown = systemctl(&[
        "show",
        unit,
        "-p",
        "ActiveState,SubState,UnitFileState,ActiveEnterTimestamp,NRestarts",
    ])?;
    let field = |name: &str| {
        shown
            .lines()
            .filter_map(|l| l.split_once('='))
            .find(|f| f.0 == name)
            .map(|f| f.1.to_owned())
    };
    Ok(Service {
        state: field("ActiveState").unwrap_or_else(|| "unknown".into()),
        boot: field("UnitFileState").as_deref() == Some("enabled"),
        since: field("ActiveEnterTimestamp").unwrap_or_default(),
        restarts: field("NRestarts").unwrap_or_else(|| "0".into()),
    })
}

pub fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Bytes on the disk that holds the models.
pub fn disk(folder: &Path) -> Json {
    let shown = run("df", &["-B1", "--output=size,avail", &folder.display().to_string()]).unwrap_or_default();
    let numbers: Vec<u64> = shown.split_whitespace().filter_map(|w| w.parse().ok()).collect();
    match numbers[..] {
        [total, free] => obj([("total", n(total)), ("free", n(free))]),
        _ => Json::Null,
    }
}

/// Write a whole file or leave the old one.
pub fn put(path: &Path, content: &str) -> Result<()> {
    let new = PathBuf::from(format!("{}.new", path.display()));
    fs::write(&new, content)
        .and_then(|()| fs::rename(&new, path))
        .map_err(|e| format!("{}: {e}", path.display()))
}
