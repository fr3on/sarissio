//! What the engine and the gateway say, and which models are on disk.

use std::fs;
use std::time::Duration;

use sarissio_common::json::Json;

use crate::client::{fetch, fetch_as};
use crate::keys::key_in_use;
use crate::paths::Paths;
use crate::settings::Settings;

pub fn engine_stats(paths: &Paths) -> Option<Json> {
    let stats = fetch(&paths.engine, "/stats", None, Duration::from_secs(3))?;
    let keys = [
        "running",
        "waiting",
        "kv_tokens_used",
        "kv_tokens_total",
        "prefix_hit_rate",
        "decode_tps",
        "prefill_tps",
        "total_requests",
        "max_num_seqs",
        "preemptions",
        "uptime_s",
        "version",
    ];
    Some(Json::Object(
        keys.iter()
            .map(|k| (k.to_string(), stats.get(k).cloned().unwrap_or(Json::Null)))
            .collect(),
    ))
}

/// The model files, by name.
pub fn models(paths: &Paths) -> Vec<(String, u64)> {
    let mut found: Vec<(String, u64)> = fs::read_dir(&paths.engine_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, fs::metadata(e.path()).ok()?.len())))
        .filter(|(name, _)| name.ends_with(".rad") && !name.starts_with('.'))
        .collect();
    found.sort();
    found
}

pub fn gateway_status(paths: &Paths, value: &Settings) -> Option<Json> {
    let key = if value.auth {
        fs::read_to_string(key_in_use(paths)).unwrap_or_default()
    } else {
        String::new()
    };
    fetch_as(&value.listen, "/status.json", None, Duration::from_secs(3), key.trim())
}

/// Requests the model server is answering now.
pub fn busy(paths: &Paths) -> i64 {
    let running = engine_stats(paths).and_then(|v| match v.get("running") {
        Some(Json::Number(n)) => n.parse::<f64>().ok(),
        _ => None,
    });
    running.unwrap_or(0.0) as i64
}
