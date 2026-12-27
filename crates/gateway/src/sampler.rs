//! The background record of the card and the model server.

use std::path::Path;
use std::time::Duration;

use sarissio_common::json::Json;
use sarissio_common::{gpu, history};

use crate::{engine, engine_log};

/// Record the card and the model server: every 10 s while it works, every minute at rest.
pub fn sample(folder: &Path, upstream: &str) {
    let mut since_last = 60;
    // The first pass reads the whole journal; later ones only what is recent.
    let (mut asked, mut since) = (std::collections::HashMap::new(), 0);
    loop {
        // A few seconds behind, so that the gateway has noted a request before it is filled in.
        let started = history::now();
        let mut done = engine_log::parse(&engine_log::journal(since), &mut asked);
        done.retain(|d| d.at + 4 <= started);
        if !done.is_empty() {
            if let Err(e) = history::open(folder).and_then(|db| engine_log::store(&db, &done)) {
                eprintln!("history: {e}");
            }
        }
        since = started.saturating_sub(900);
        // With several models in one engine, /stats has to name one: the one that writes.
        let stats = ["/stats", "/stats?model=qwen4"].into_iter().find_map(|path| {
            let answer = Json::parse(&engine::get(upstream, path)?)?;
            answer.get("kv_tokens_total").is_some().then_some(answer)
        });
        // SGLang has no /stats: its metrics give what matters here.
        let sglang = stats.is_none().then(|| engine::sglang_load(upstream)).flatten();
        let value = |key: &str| match (sglang, key) {
            (Some(load), "running") => Json::Number(load.running.round().to_string()),
            (Some(load), "decode_tps") => Json::Number(load.speed.to_string()),
            (Some(load), "kv_tokens_used") => Json::Number(load.used.to_string()),
            (Some(load), "kv_tokens_total") => Json::Number(load.pool.to_string()),
            _ => stats.as_ref().and_then(|s| s.get(key)).cloned().unwrap_or(Json::Null),
        };
        let working = matches!(value("running"), Json::Number(n) if n != "0");
        if working || since_last >= 60 {
            let gpu = gpu::read();
            let card = |key: &str| gpu.get(key).cloned().unwrap_or(Json::Null);
            history::add(
                folder,
                "samples",
                vec![
                    ("busy", card("busy")),
                    ("temp", card("temp")),
                    ("watts", card("watts")),
                    ("up", Json::Bool(stats.is_some() || sglang.is_some())),
                    ("running", value("running")),
                    (
                        "speed",
                        if working {
                            value("decode_tps")
                        } else {
                            Json::Number("0".into())
                        },
                    ),
                    (
                        "read",
                        if working {
                            value("prefill_tps")
                        } else {
                            Json::Number("0".into())
                        },
                    ),
                    ("used", value("kv_tokens_used")),
                    ("pool", value("kv_tokens_total")),
                ],
            );
            since_last = 0;
        }
        std::thread::sleep(Duration::from_secs(10));
        since_last += 10;
    }
}
