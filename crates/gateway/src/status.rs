//! What the proxy has seen lately, and what the model server says about itself.
//! Counts and timings only: no message text is kept.

use std::collections::{BTreeMap, VecDeque};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::http::status_of;
use sarissio_common::json::Json;
use crate::rewrite::Report;
use crate::engine_log;
use sarissio_common::{gpu, history};

const KEPT: usize = 20;

pub struct Chat {
    at: Instant,
    report: Report,
    first_byte: Option<Duration>,
    total: Duration,
    ok: bool,
}

/// A request being answered now.
struct Active {
    since: Instant,
    removed: usize,
    messages: usize,
    context: usize,
    writing: bool,
}

#[derive(Default)]
pub struct Stats {
    active: BTreeMap<u64, Active>,
    started: u64,
    chats: u64,
    recent: VecDeque<Chat>,
}

impl Stats {
    /// Note a request as in progress; returns the number to `finish` it with.
    pub fn start(&mut self, report: &Report) -> u64 {
        self.started += 1;
        let active = Active {
            since: Instant::now(),
            removed: report.thoughts_dropped + report.repeats_dropped,
            messages: report.messages,
            context: report.estimate,
            writing: false,
        };
        self.active.insert(self.started, active);
        self.started
    }

    /// The first of the answer has arrived.
    pub fn writing(&mut self, id: u64) {
        if let Some(active) = self.active.get_mut(&id) {
            active.writing = true;
        }
    }

    pub fn finish(&mut self, id: u64) {
        self.active.remove(&id);
    }

    pub fn record(&mut self, report: Report, first_byte: Option<Duration>, total: Duration, ok: bool) {
        self.chats += 1;
        self.recent.truncate(KEPT - 1);
        self.recent.push_front(Chat {
            at: Instant::now(),
            report,
            first_byte,
            total,
            ok,
        });
    }
}

/// `GET path` from the model server, giving up quickly. `None` unless it says 200.
fn get(upstream: &str, path: &str) -> Option<String> {
    let wait = Duration::from_secs(1);
    let address = upstream.to_socket_addrs().ok()?.next()?;
    let mut server = TcpStream::connect_timeout(&address, wait).ok()?;
    server.set_read_timeout(Some(wait)).ok()?;
    write!(
        server,
        "GET {path} HTTP/1.1\r\nHost: {upstream}\r\nConnection: close\r\n\r\n"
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
fn server(upstream: &str) -> Vec<(&'static str, String)> {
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

/// A finished request, as the history keeps it.
pub fn entry(
    path: &str,
    report: Option<&Report>,
    first_byte: Option<Duration>,
    total: Duration,
    ok: bool,
) -> Vec<(&'static str, Json)> {
    let number = |n: String| Json::Number(n);
    let mut fields = vec![
        ("path", Json::String(path.to_owned())),
        (
            "first",
            first_byte.map_or(Json::Null, |d| number(format!("{:.2}", d.as_secs_f64()))),
        ),
        ("total", number(format!("{:.2}", total.as_secs_f64()))),
        ("ok", Json::Bool(ok)),
    ];
    if let Some(r) = report {
        fields.push(("messages", number(r.messages.to_string())));
        fields.push(("context", number(r.estimate.to_string())));
        fields.push(("thoughts", number(r.thoughts_dropped.to_string())));
        fields.push(("repeats", number(r.repeats_dropped.to_string())));
    }
    fields
}

/// Record the card and the model server: every 10 s while it works, every minute at rest.
pub fn sample(folder: &Path, upstream: &str) {
    let mut since_last = 60;
    // The first pass reads the whole journal; later ones only what is recent.
    let (mut asked, mut since) = (std::collections::HashMap::new(), 0);
    loop {
        // A few seconds behind, so that the proxy has noted a request before it is filled in.
        let started = history::now();
        let mut done = engine_log::parse(&engine_log::journal(since), &mut asked);
        done.retain(|d| d.at + 4 <= started);
        if !done.is_empty() {
            if let Err(e) = history::open(folder).and_then(|db| engine_log::store(&db, &done)) {
                eprintln!("history: {e}");
            }
        }
        since = started.saturating_sub(900);
        let stats = get(upstream, "/stats").and_then(|body| Json::parse(&body));
        let value = |key: &str| stats.as_ref().and_then(|s| s.get(key)).cloned().unwrap_or(Json::Null);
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
                    ("up", Json::Bool(stats.is_some())),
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

fn seconds(d: Duration) -> String {
    format!("{:.1} s", d.as_secs_f64())
}

/// A page that reloads itself. Everything in it is made here from numbers.
pub fn page(stats: &std::sync::Mutex<Stats>, upstream: &str) -> String {
    let rows = server(upstream);
    let stats = stats.lock().unwrap_or_else(|p| p.into_inner());
    let mut out = String::from(
        "<!doctype html><meta charset=utf-8><meta http-equiv=refresh content=5>\
<meta name=viewport content=\"width=device-width\"><title>agent server</title>\
<style>body{font:15px system-ui;margin:2rem auto;max-width:56rem;padding:0 1rem;color-scheme:light dark}\
table{border-collapse:collapse;width:100%;margin:1rem 0}td,th{text-align:right;padding:.3rem .6rem;border-bottom:1px solid #8884}\
td:first-child,th:first-child{text-align:left}</style><h1>Agent server</h1><table>",
    );
    for (label, value) in rows {
        out += &format!("<tr><td>{label}</td><td>{value}</td></tr>");
    }
    out += &format!(
        "<tr><td>Chat requests since start</td><td>{}</td></tr></table><h2>Latest requests</h2>\
<table><tr><th>ago</th><th>messages</th><th>context (about)</th><th>thoughts removed</th>\
<th>repeats removed</th><th>first token</th><th>total</th></tr>",
        stats.chats
    );
    for c in &stats.recent {
        out += &format!(
            "<tr><td>{} s</td><td>{}</td><td>{}k</td><td>{}</td><td>{}</td><td>{}</td><td>{}{}</td></tr>",
            c.at.elapsed().as_secs(),
            c.report.messages,
            c.report.estimate / 1000,
            c.report.thoughts_dropped,
            c.report.repeats_dropped,
            c.first_byte.map_or("-".into(), seconds),
            seconds(c.total),
            if c.ok { "" } else { " (failed)" },
        );
    }
    out + "</table>"
}

/// The same facts for programs.
pub fn json(stats: &std::sync::Mutex<Stats>, upstream: &str) -> String {
    fn number(n: impl ToString) -> Json {
        Json::Number(n.to_string())
    }
    fn object(fields: Vec<(&str, Json)>) -> Json {
        Json::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    }
    let server = server(upstream)
        .into_iter()
        .map(|(label, value)| Json::Array(vec![Json::String(label.into()), Json::String(value)]))
        .collect();
    let stats = stats.lock().unwrap_or_else(|p| p.into_inner());
    let recent = stats
        .recent
        .iter()
        .map(|c| {
            object(vec![
                ("ago", number(c.at.elapsed().as_secs())),
                ("messages", number(c.report.messages)),
                ("context", number(c.report.estimate)),
                ("thoughts", number(c.report.thoughts_dropped)),
                ("repeats", number(c.report.repeats_dropped)),
                ("first", c.first_byte.map_or(Json::Null, |d| number(d.as_secs_f64()))),
                ("total", number(c.total.as_secs_f64())),
                ("ok", Json::Bool(c.ok)),
            ])
        })
        .collect();
    let active = stats
        .active
        .values()
        .map(|a| {
            object(vec![
                ("seconds", number(a.since.elapsed().as_secs())),
                ("messages", number(a.messages)),
                ("context", number(a.context)),
                ("removed", number(a.removed)),
                ("writing", Json::Bool(a.writing)),
            ])
        })
        .collect();
    let mut out = String::new();
    object(vec![
        ("active", Json::Array(active)),
        ("server", Json::Array(server)),
        ("chats", number(stats.chats)),
        ("recent", Json::Array(recent)),
    ])
    .write(&mut out);
    out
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
