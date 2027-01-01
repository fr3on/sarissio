//! `status` and `config`: the state of the server.

use std::fs;
use std::thread;
use std::time::Duration;

use sarissio_common::gpu;
use sarissio_common::install::ENGINE_UNIT;
use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj, s};

use crate::client::fetch;
use crate::engine::{engine_stats, gateway_status, models};
use crate::paths::Paths;
use crate::settings::{external, settings};
use crate::system::{disk, read, run, service};
use crate::{Result, UNITS};

/// (file, what it reads, the checkpoint it was converted from), for files made by hand
const MODELS: [(&str, &str, &str); 2] = [
    ("qwen4-vis.rad", "reads images", "Q4_K_M GGUF"),
    ("qwen4-gguf.rad", "no images", "Q4_K_M GGUF"),
];

/// Whether a model reads images and reasons: from the card a download brought, or what is
/// known of the two converted by hand.
fn abilities(paths: &Paths, file: &str) -> (Json, Json) {
    let note = MODELS.iter().find(|m| m.0 == file).map_or("", |m| m.1);
    let by_hand = MODELS.iter().any(|m| m.0 == file);
    let card = fs::read_to_string(paths.engine_dir.join(file).with_extension("json"))
        .ok()
        .and_then(|text| Json::parse(&text));
    let about = |key: &str, fallback: bool| {
        let said = card.as_ref().and_then(|c| c.get(key)).cloned();
        said.unwrap_or(Json::Bool(fallback))
    };
    (about("vision", note == "reads images"), about("reasoning", by_hand))
}

pub fn status(paths: &Paths) -> Result<Json> {
    let value = settings(paths)?;
    let gateway = gateway_status(paths, &value);
    let sglang = crate::sglang::used(paths);
    let found = if sglang {
        crate::sglang::models(paths)
    } else {
        models(paths)
    };
    let models = found.into_iter().map(|(file, bytes)| {
        let (note, from) = MODELS.iter().find(|m| m.0 == file).map_or(("", ""), |m| (m.1, m.2));
        let path = if sglang {
            crate::sglang::folder(paths).join(&file)
        } else {
            paths.engine_dir.join(&file)
        };
        let modified = fs::metadata(&path).and_then(|m| m.modified()).ok();
        let modified = modified
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        // A downloaded model brings its card; the two converted by hand have none.
        let card = fs::read_to_string(path.with_extension("json"))
            .ok()
            .and_then(|text| Json::parse(&text));
        let by_hand = MODELS.iter().any(|m| m.0 == file);
        let about = |key: &str, fallback: Json| card.as_ref().and_then(|c| c.get(key)).cloned().unwrap_or(fallback);
        let (vision, reasoning) = abilities(paths, &file);
        let task = if vision == Json::Bool(true) {
            "image-text-to-text"
        } else if by_hand {
            "text-generation"
        } else {
            ""
        };
        let base = if by_hand { "Qwen/Qwen4-35B-A3B" } else { "" };
        obj([
            ("vision", vision),
            ("reasoning", reasoning),
            ("task", about("task", s(task))),
            ("base", about("base", s(base))),
            ("file", s(file)),
            ("bytes", n(bytes)),
            ("arch", crate::arch::of(&path)),
            ("note", s(note)),
            ("from", s(from)),
            ("path", s(path.display().to_string())),
            ("modified", n(modified)),
        ])
    });
    let external = external(paths);
    // An engine run by hand has no /stats and no service: whether it answers is all there is.
    let served = (external || sglang) && fetch(&paths.engine, "/v1/models", None, Duration::from_secs(5)).is_some();
    let engine = match engine_stats(paths) {
        None if served => Some(obj([("running", n(0))])),
        stats => stats,
    };
    let mut services = Vec::new();
    for (name, unit) in UNITS {
        let mut v = service(unit)?;
        if external {
            let up = if name == "engine" { served } else { gateway.is_some() };
            v.state = if up { "active" } else { "inactive" }.into();
        }
        let json = obj([
            ("state", s(v.state)),
            ("boot", Json::Bool(v.boot)),
            ("since", s(v.since)),
            ("restarts", s(v.restarts)),
        ]);
        services.push((name.to_owned(), json));
    }
    // A model server that dies and is started again looks forever like one that is starting.
    let crash = if !external && engine.is_none() { crashed() } else { None };
    Ok(obj([
        ("crash", crash.map_or(Json::Null, s)),
        (
            "boot",
            if sglang && !external {
                crate::boot::stage()
            } else {
                Json::Null
            },
        ),
        ("gpu", gpu::read()),
        ("gpus", gpu::all()),
        ("driver", gpu::driver()),
        ("cards", Json::Number(crate::settings::cards().to_string())),
        ("host", host()),
        ("external", Json::Bool(external)),
        // Radiance's models can be downloaded here, but not run.
        ("nvidia_only", Json::Bool(gpu::nvidia_only())),
        ("sglang", Json::Bool(sglang)),
        // The longest request the loaded model takes.
        (
            "limit",
            if sglang {
                n(crate::sglang::longest(paths, &value.model))
            } else {
                Json::Null
            },
        ),
        ("engine", engine.unwrap_or(Json::Null)),
        ("gateway", gateway.unwrap_or(Json::Null)),
        ("settings", value.json()),
        ("loads", crate::apply::load_times(paths)),
        ("models", Json::Array(models.collect())),
        (
            "disk",
            disk(&if sglang {
                crate::sglang::folder(paths)
            } else {
                paths.engine_dir.clone()
            }),
        ),
        ("versions", obj([("gateway", s(env!("CARGO_PKG_VERSION")))])),
        ("services", Json::Object(services)),
        ("address", s(value.listen.clone())),
        ("password", Json::Bool(value.auth)),
    ]))
}

/// Busy and all time of every processor so far, from the first line of /proc/stat.
fn cpu_times(stat: &str) -> Option<(u64, u64)> {
    let line = stat.lines().next()?.strip_prefix("cpu ")?;
    let spent: Vec<u64> = line.split_whitespace().take(8).filter_map(|v| v.parse().ok()).collect();
    let all: u64 = spent.iter().sum();
    // The fourth and fifth are doing nothing and waiting for the disk.
    Some((all - spent.get(3)? - spent.get(4)?, all))
}

/// Memory in use and in all, in bytes, from /proc/meminfo.
fn memory_use(meminfo: &str) -> Option<(u64, u64)> {
    let kib = |name: &str| {
        let line = meminfo.lines().find_map(|l| l.strip_prefix(name))?;
        line.split_whitespace().next()?.parse::<u64>().ok()
    };
    let total = kib("MemTotal:")?;
    Some(((total - kib("MemAvailable:")?) * 1024, total * 1024))
}

/// What the processor and memory are doing now, or null.
fn host() -> Json {
    let sample = || cpu_times(&fs::read_to_string("/proc/stat").unwrap_or_default());
    let before = sample();
    thread::sleep(Duration::from_millis(200));
    let cpu = before.zip(sample()).and_then(|((busy, all), (busy_then, all_then))| {
        (100 * busy_then.saturating_sub(busy)).checked_div(all_then.saturating_sub(all))
    });
    let Some((used, total)) = memory_use(&fs::read_to_string("/proc/meminfo").unwrap_or_default()) else {
        return Json::Null;
    };
    obj([
        ("cpu", cpu.map_or(Json::Null, n)),
        ("used", n(used)),
        ("total", n(total)),
    ])
}

/// Why the model server last died, when systemd has had to restart it or has given up.
fn crashed() -> Option<String> {
    let now = service(ENGINE_UNIT).ok()?;
    if now.state != "failed" && matches!(now.restarts.as_str(), "" | "0") {
        return None;
    }
    let said = run(
        "journalctl",
        &[
            "--user",
            "-u",
            ENGINE_UNIT,
            "--since",
            "-15min",
            "-g",
            r#"(Error|Exception)(: |\(")"#,
            "-n",
            "1",
            "-o",
            "cat",
            "--no-pager",
        ],
    )
    .unwrap_or_default();
    Some(error_in(&said).unwrap_or_else(|| "The logs say why.".to_owned()))
}

/// The error in a log line, without what the engine puts before it.
fn error_in(line: &str) -> Option<String> {
    let line = line.lines().last()?.trim();
    let at = ["Error: ", "Exception: ", "Error(\"", "Exception(\""]
        .iter()
        .find_map(|m| line.find(m))?;
    let start = line[..at].rfind(' ').map_or(0, |space| space + 1);
    Some(line[start..].chars().take(400).collect())
}

pub fn config(paths: &Paths) -> Result<Json> {
    // SGLang has no settings file of its own: its service says what it was started with.
    let engine_file = if crate::sglang::used(paths) {
        crate::sglang::service_file()
    } else {
        paths.yaml.clone()
    };
    let files = Json::Array(vec![
        s(engine_file.display().to_string()),
        s(paths.env.display().to_string()),
    ]);
    let said = run(
        "journalctl",
        &[
            "--user",
            "-u",
            ENGINE_UNIT,
            "-g",
            "vram_(weights|kv) ",
            "-n",
            "2",
            "-o",
            "cat",
            "--no-pager",
        ],
    )
    .unwrap_or_default();
    // GiB the engine reported when it last started.
    let gib = |name: &str| {
        let line = said.lines().rev().find(|l| l.contains(name))?;
        line.split_once(name)?.1.split_whitespace().next()?.parse::<f64>().ok()
    };
    let memory = obj([
        ("weights", gib("vram_weights").map_or(Json::Null, n)),
        ("kv", gib("vram_kv").map_or(Json::Null, n)),
    ]);
    Ok(obj([
        ("engine", s(read(&engine_file)?)),
        ("gateway", s(read(&paths.env)?)),
        ("files", files),
        ("memory", memory),
    ]))
}

/// The model files, and which of them the engine is set to load.
pub fn model_files(paths: &Paths) -> Result<Json> {
    // Only what a request can be switched to by name.
    let files: Vec<String> = crate::engine::models(paths)
        .into_iter()
        .filter(|m| !crate::engine::decides(paths, &m.0))
        .map(|m| m.0)
        .collect();
    let abilities = files.iter().map(|file| {
        let (vision, reasoning) = abilities(paths, file);
        (file.clone(), obj([("vision", vision), ("reasoning", reasoning)]))
    });
    let abilities = Json::Object(abilities.collect());
    Ok(Json::Object(vec![
        ("loaded".into(), Json::String(crate::settings::settings(paths)?.model)),
        (
            "models".into(),
            Json::Array(files.into_iter().map(Json::String).collect()),
        ),
        ("abilities".into(), abilities),
    ]))
}

#[cfg(test)]
mod crash_tests {
    #[test]
    fn the_error_is_read_out_of_a_log_line() {
        let line = "[2026-12-27 10:22:02] RuntimeError: Not enough GPU memory. Try: (1) less";
        assert_eq!(
            super::error_in(line).unwrap(),
            "RuntimeError: Not enough GPU memory. Try: (1) less"
        );
        assert_eq!(super::error_in("Loading weights"), None);
    }
}

#[cfg(test)]
mod host_tests {
    use super::{cpu_times, memory_use};

    #[test]
    fn processor_and_memory_use_are_read() {
        assert_eq!(cpu_times("cpu  10 0 5 80 5 0 0 0 0 0\ncpu0 1"), Some((15, 100)));
        assert_eq!(
            memory_use("MemTotal: 100 kB\nMemFree: 1 kB\nMemAvailable: 60 kB\n"),
            Some((40960, 102400))
        );
        assert_eq!(memory_use(""), None);
    }
}
