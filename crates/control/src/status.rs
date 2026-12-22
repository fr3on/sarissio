//! `status` and `config`: the state of the server.

use std::fs;

use sarissio_common::gpu;
use sarissio_common::install::ENGINE_UNIT;
use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj, s};

use crate::engine::{engine_stats, gateway_status, models};
use crate::paths::Paths;
use crate::settings::settings;
use crate::system::{disk, read, run, service};
use crate::{Result, UNITS};

/// (file, what it reads, the checkpoint it was converted from)
const MODELS: [(&str, &str, &str); 2] = [
    ("qwen4-vis.rad", "reads images", "Q4_K_M GGUF"),
    ("qwen4-gguf.rad", "no images", "Q4_K_M GGUF"),
];

pub fn status(paths: &Paths) -> Result<Json> {
    let value = settings(paths)?;
    let gateway = gateway_status(paths, &value);
    let models = models(paths).into_iter().map(|(file, bytes)| {
        let (note, from) = MODELS.iter().find(|m| m.0 == file).map_or(("", ""), |m| (m.1, m.2));
        let path = paths.engine_dir.join(&file);
        let modified = fs::metadata(&path).and_then(|m| m.modified()).ok();
        let modified = modified
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        obj([
            ("file", s(file)),
            ("bytes", n(bytes)),
            ("note", s(note)),
            ("from", s(from)),
            ("path", s(path.display().to_string())),
            ("modified", n(modified)),
        ])
    });
    let mut services = Vec::new();
    for (name, unit) in UNITS {
        let v = service(unit)?;
        let json = obj([
            ("state", s(v.state)),
            ("boot", Json::Bool(v.boot)),
            ("since", s(v.since)),
            ("restarts", s(v.restarts)),
        ]);
        services.push((name.to_owned(), json));
    }
    Ok(obj([
        ("gpu", gpu::read()),
        ("engine", engine_stats(paths).unwrap_or(Json::Null)),
        ("gateway", gateway.unwrap_or(Json::Null)),
        ("settings", value.json()),
        ("models", Json::Array(models.collect())),
        ("disk", disk(&paths.engine_dir)),
        ("versions", obj([("gateway", s(env!("CARGO_PKG_VERSION")))])),
        ("services", Json::Object(services)),
        ("address", s(value.listen.clone())),
        ("password", Json::Bool(value.auth)),
    ]))
}

pub fn config(paths: &Paths) -> Result<Json> {
    let files = Json::Array(vec![
        s(paths.yaml.display().to_string()),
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
        ("engine", s(read(&paths.yaml)?)),
        ("gateway", s(read(&paths.env)?)),
        ("files", files),
        ("memory", memory),
    ]))
}
