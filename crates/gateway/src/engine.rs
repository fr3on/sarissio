//! Asking the model server about itself.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use sarissio_common::json::Json;
use sarissio_common::prom::metric;

use crate::http::status_of;

/// `GET path` from the model server, giving up quickly. `None` unless it says 200.
pub fn get(upstream: &str, path: &str) -> Option<String> {
    ask(upstream, "GET", path, "", Duration::from_secs(1))
}

/// `POST` a JSON body, the same way.
pub fn post(upstream: &str, path: &str, body: &str) -> Option<String> {
    // A judgement is worth waiting longer for than a status line.
    ask(upstream, "POST", path, body, Duration::from_secs(5))
}

/// As `post`, for the writing model, which may be busy answering others.
pub fn review(upstream: &str, path: &str, body: &str) -> Option<String> {
    ask(upstream, "POST", path, body, Duration::from_secs(30))
}

fn ask(upstream: &str, method: &str, path: &str, body: &str, wait: Duration) -> Option<String> {
    let address = upstream.to_socket_addrs().ok()?.next()?;
    let mut server = TcpStream::connect_timeout(&address, wait).ok()?;
    server.set_read_timeout(Some(wait)).ok()?;
    write!(
        server,
        "{method} {path} HTTP/1.1\r\nHost: {upstream}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .ok()?;
    let mut reply = Vec::new();
    // A server that keeps the connection open still leaves what it sent.
    let _ = server.take(1 << 20).read_to_end(&mut reply);
    let reply = String::from_utf8_lossy(&reply);
    let (head, body) = reply.split_once("\r\n\r\n")?;
    (status_of(head.as_bytes()) == Some(200)).then(|| body.to_owned())
}

/// Whether the model list says SGLang serves it; `None` while there is no answer.
pub fn is_sglang(upstream: &str) -> Option<bool> {
    let list = Json::parse(&get(upstream, "/v1/models")?)?;
    let Some(Json::Array(data)) = list.get("data") else {
        return None;
    };
    Some(data.first()?.get("owned_by").and_then(Json::as_str) == Some("sglang"))
}

/// The name SGLang serves its model under; `None` for any other engine.
pub fn sglang_model(upstream: &str) -> Option<String> {
    let list = Json::parse(&get(upstream, "/v1/models")?)?;
    let Some(Json::Array(data)) = list.get("data") else {
        return None;
    };
    let first = data.first()?;
    (first.get("owned_by")?.as_str()? == "sglang").then(|| first.get("id")?.as_str().map(str::to_owned))?
}

/// What SGLang's metrics say now.
#[derive(Clone, Copy)]
pub struct Load {
    pub running: f64,
    /// Tokens written a second.
    pub speed: f64,
    /// Context memory in use and in all, in tokens.
    pub used: f64,
    pub pool: f64,
}

pub fn sglang_load(upstream: &str) -> Option<Load> {
    let metrics = get(upstream, "/metrics")?;
    let value = |name| metric(&metrics, name).unwrap_or(0.0);
    Some(Load {
        running: metric(&metrics, "sglang:num_running_reqs")?,
        speed: value("sglang:gen_throughput"),
        used: value("sglang:num_used_tokens"),
        pool: value("sglang:max_total_num_tokens"),
    })
}

/// The model server's state as label and value; only what it reports.
pub fn facts(upstream: &str) -> Vec<(&'static str, String)> {
    if get(upstream, "/health").is_none() {
        return vec![("Model server", "down".into())];
    }
    let metrics = get(upstream, "/metrics").unwrap_or_default();
    let sglang = metrics.contains("sglang:");
    let name = if sglang {
        "SGLang, up"
    } else if metrics.contains("radiance:") {
        "Radiance, up"
    } else {
        "up"
    };
    let mut rows = vec![("Model server", name.to_owned())];
    let names = if sglang {
        [
            "sglang:num_running_reqs",
            "sglang:num_queue_reqs",
            "sglang:token_usage",
            "sglang:cache_hit_rate",
        ]
    } else {
        [
            "vllm:num_requests_running",
            "vllm:num_requests_waiting",
            "vllm:kv_cache_usage_perc",
            "vllm:gpu_prefix_cache_hit_rate",
        ]
    };
    for (label, key, share) in [
        ("Requests running", names[0], false),
        ("Requests waiting", names[1], false),
        ("Context memory in use", names[2], true),
        ("Prompt reused from cache", names[3], true),
    ] {
        if let Some(v) = metric(&metrics, key) {
            let text = if share {
                format!("{:.0}%", v * 100.0)
            } else {
                format!("{v:.0}")
            };
            rows.push((label, text));
        }
    }
    rows
}
