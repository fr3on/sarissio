//! Asking the model server about itself.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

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

/// The value of one Prometheus line, by metric name.
fn metric(text: &str, name: &str) -> Option<f64> {
    text.lines()
        .find(|l| l.strip_prefix(name).is_some_and(|r| r.starts_with(['{', ' '])))
        .and_then(|l| l.rsplit(' ').next()?.parse().ok())
}

/// The model server's state as label and value; only what it reports.
pub fn facts(upstream: &str) -> Vec<(&'static str, String)> {
    if get(upstream, "/health").is_none() {
        return vec![("Model server", "down".into())];
    }
    let metrics = get(upstream, "/metrics").unwrap_or_default();
    let name = if metrics.contains("radiance:") {
        "Radiance, up"
    } else {
        "up"
    };
    let mut rows = vec![("Model server", name.to_owned())];
    for (label, key, share) in [
        ("Requests running", "vllm:num_requests_running", false),
        ("Requests waiting", "vllm:num_requests_waiting", false),
        ("Context memory in use", "vllm:kv_cache_usage_perc", true),
        ("Prompt reused from cache", "vllm:gpu_prefix_cache_hit_rate", true),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_metric_by_its_whole_name() {
        let text = "# HELP a\na_total{m=\"x\"} 5\na{m=\"x\"} 0.25\n";
        assert_eq!(metric(text, "a"), Some(0.25));
        assert_eq!(metric(text, "b"), None);
    }
}
