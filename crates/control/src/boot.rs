//! What SGLang is doing while it starts. The first start on a card compiles GPU code, which
//! takes many minutes and otherwise looks like nothing is happening.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use sarissio_common::install::ENGINE_UNIT;
use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj};

use crate::system::{run, systemctl};

/// The compiler runs as part of the model server's service.
pub fn compiling() -> bool {
    let unit = format!("{ENGINE_UNIT}.service");
    fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| {
        let of = |file: &str| fs::read_to_string(e.path().join(file)).unwrap_or_default();
        matches!(of("comm").trim(), "nvcc" | "cicc" | "ptxas" | "cc1plus") && of("cgroup").contains(&unit)
    })
}

/// The compiled pieces written since `from`.
fn built(folder: &Path, from: SystemTime) -> u64 {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .map(|e| {
            let path = e.path();
            if path.is_dir() {
                built(&path, from)
            } else {
                let new = e.metadata().and_then(|m| m.modified()).is_ok_and(|at| at >= from);
                u64::from(new && path.extension().is_some_and(|x| x == "so"))
            }
        })
        .sum()
}

fn said(since: u64, line: &str) -> bool {
    let from = format!("@{since}");
    let args = [
        "--user",
        "-u",
        ENGINE_UNIT,
        "--since",
        &from,
        "-g",
        line,
        "-n",
        "1",
        "-o",
        "cat",
        "-q",
        "--no-pager",
    ];
    run("journalctl", &args).is_ok_and(|out| !out.trim().is_empty())
}

/// The stage the running model server is at, or null once it has said it is ready.
pub fn stage() -> Json {
    let started = systemctl(&["show", ENGINE_UNIT, "-p", "MainPID", "--value"])
        .ok()
        .and_then(|pid| pid.trim().parse::<u32>().ok())
        .filter(|pid| *pid > 0)
        .and_then(|pid| fs::metadata(format!("/proc/{pid}")).ok()?.modified().ok());
    let Some(started) = started else {
        return Json::Null;
    };
    let since = started.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let compiling = compiling();
    if !compiling && said(since, "ready to roll") {
        return Json::Null;
    }
    let cache = std::env::var_os("SGLANG_JIT_CACHE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/sglang/jit"));
    obj([
        ("seconds", n(started.elapsed().map_or(0, |d| d.as_secs()))),
        ("weights", Json::Bool(said(since, "Load weight end"))),
        ("compiling", Json::Bool(compiling)),
        ("built", n(built(&cache, started))),
    ])
}
