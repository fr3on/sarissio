//! What the engine and the gateway say, and which models are on disk.

use std::fs;
use std::time::Duration;

use sarissio_common::json::Json;
use sarissio_common::jv::obj;

use sarissio_common::prom::metric;

use crate::client::{fetch, fetch_as, text};
use crate::keys::key_in_use;
use crate::paths::Paths;
use crate::settings::Settings;

pub fn engine_stats(paths: &Paths) -> Option<Json> {
    // With a second model loaded the engine only answers for a model that is named.
    let get = |path| fetch(&paths.engine, path, None, Duration::from_secs(3));
    let Some(stats) = get("/stats").or_else(|| get("/stats?model=qwen4")) else {
        return sglang_stats(paths);
    };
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
    let mut fields: Vec<(String, Json)> = keys
        .iter()
        .map(|k| (k.to_string(), stats.get(k).cloned().unwrap_or(Json::Null)))
        .collect();
    if let Some(fit) = backed(&stats) {
        for (key, value) in &mut fields {
            if key == "kv_tokens_total" {
                *value = Json::Number(fit.to_string());
            }
        }
    }
    // Graphics memory each loaded model holds, by the name it is served under.
    if let Some(Json::Array(list)) = get("/v1/models").as_ref().and_then(|l| l.get("data")) {
        let held = list.iter().filter_map(|m| {
            let name = m.get("id").and_then(Json::as_str)?;
            Some((name.to_owned(), m.get("vram_bytes_per_card")?.clone()))
        });
        fields.push(("vram".into(), Json::Object(held.collect())));
    }
    Some(Json::Object(fields))
}

/// How many tokens the graphics memory really holds. A paged cache gives the whole range
/// it can address as its size (5M tokens on a 32 GB card), with only part of it backed.
/// `None` when the reported size already fits.
fn backed(stats: &Json) -> Option<u64> {
    let number = |key: &str| match stats.get(key) {
        Some(Json::Number(n)) => n.parse::<f64>().ok(),
        _ => None,
    };
    let (tokens, there, range) = (
        number("kv_tokens_total")?,
        number("kv_bytes_total")?,
        number("kv_bytes_carved")?,
    );
    (there > 0.0 && there < range).then(|| (tokens * there / range) as u64)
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

/// Whether a file is a decision model, as its card says: it answers questions, not chats.
pub fn decides(paths: &Paths, file: &str) -> bool {
    let card = fs::read_to_string(paths.engine_dir.join(file).with_extension("json"));
    let card = card.ok().and_then(|text| Json::parse(&text));
    card.as_ref().and_then(|c| c.get("task")).and_then(Json::as_str) == Some("decision")
}

pub fn gateway_status(paths: &Paths, value: &Settings) -> Option<Json> {
    let key = if value.auth {
        fs::read_to_string(key_in_use(paths)).unwrap_or_default()
    } else {
        String::new()
    };
    fetch_as(&value.listen, "/status.json", None, Duration::from_secs(3), key.trim())
}

/// The same numbers from SGLang, which has only its metrics.
fn sglang_stats(paths: &Paths) -> Option<Json> {
    let metrics = text(&paths.engine, "/metrics", None, Duration::from_secs(3), "")?;
    let running = metric(&metrics, "sglang:num_running_reqs")?;
    let value = |name| metric(&metrics, name).map_or(Json::Null, |v| Json::Number(v.to_string()));
    // The speed stays at its last value once the work is done.
    let speed = if running > 0.0 {
        value("sglang:gen_throughput")
    } else {
        Json::Number("0".into())
    };
    Some(obj([
        ("running", value("sglang:num_running_reqs")),
        ("waiting", value("sglang:num_queue_reqs")),
        ("kv_tokens_used", value("sglang:num_used_tokens")),
        ("kv_tokens_total", value("sglang:max_total_num_tokens")),
        ("prefix_hit_rate", value("sglang:cache_hit_rate")),
        ("decode_tps", speed),
        ("total_requests", value("sglang:num_requests_total")),
    ]))
}

/// Requests the model server is answering now.
pub fn busy(paths: &Paths) -> i64 {
    let running = engine_stats(paths).and_then(|v| match v.get("running") {
        Some(Json::Number(n)) => n.parse::<f64>().ok(),
        _ => None,
    });
    running.unwrap_or(0.0) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paged_cache_counts_only_what_is_backed() {
        let stats = |there| {
            Json::parse(&format!(
                r#"{{"kv_tokens_total":4979424,"kv_bytes_total":{there},"kv_bytes_carved":34208628480}}"#
            ))
            .unwrap()
        };
        assert_eq!(backed(&stats("4093639680.0")), Some(595_872));
        assert_eq!(backed(&stats("34208628480")), None);
    }
}
