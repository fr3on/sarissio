//! `/status`: what the model server reports and the latest requests.

use std::sync::Mutex;
use std::time::Duration;

use super::{escape, shell};
use crate::engine;
use crate::stats::Stats;

fn seconds(d: Duration) -> String {
    format!("{:.1} s", d.as_secs_f64())
}

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s ago"),
        60..3600 => format!("{} min ago", seconds / 60),
        _ => format!("{} h ago", seconds / 3600),
    }
}

fn thousands(context: usize) -> String {
    format!("{}k", context / 1000)
}

/// One number of the strip, with a bar under it when it is a share.
fn number(label: &str, value: &str) -> String {
    let under = match value.strip_suffix('%') {
        Some(share) => format!("<div class=bar><i style=\"width:{share}%\"></i></div>"),
        None => String::new(),
    };
    format!("<div><p>{label}</p><b>{value}</b>{under}</div>")
}

/// The strip: what the model server does now, then how much has been asked of the gateway.
fn strip(facts: &[(&str, String)], chats: u64, hints: u64) -> String {
    let fact = |name: &str| facts.iter().find(|f| f.0 == name).map(|f| escape(&f.1));
    let mut out = String::from("<section class=strip>");
    if let (Some(running), Some(waiting)) = (fact("Requests running"), fact("Requests waiting")) {
        out += &number("Running / waiting", &format!("{running} / {waiting}"));
    }
    for (name, label) in [
        ("Context memory in use", "Context memory"),
        ("Prompt reused from cache", "Prompt from cache"),
    ] {
        if let Some(value) = fact(name) {
            out += &number(label, &value);
        }
    }
    out += &number("Chat requests since start", &chats.to_string());
    if hints > 0 {
        out += &number("Hints given on errors", &hints.to_string());
    }
    out + "</section>"
}

/// The requests being answered now.
fn now(stats: &Stats) -> String {
    if stats.active.is_empty() {
        return String::new();
    }
    let mut out = String::from("<h3>Now</h3><section class=live>");
    for a in stats.active.values() {
        let (class, doing) = if a.writing {
            ("tag on", "writing")
        } else {
            ("tag", "reading")
        };
        out += &format!(
            "<div><strong>{}</strong><span class=\"{class}\">{doing}</span><p>{} messages, about {} context</p><time>{} s</time></div>",
            escape(&a.agent),
            a.messages,
            thousands(a.context),
            a.since.elapsed().as_secs(),
        );
    }
    out + "</section>"
}

/// The latest requests, each with a bar as long as it took next to the longest one.
fn latest(stats: &Stats) -> String {
    if stats.recent.is_empty() {
        return "<h3>Latest requests</h3><p class=empty>No requests yet.</p>".into();
    }
    let longest = stats.recent.iter().map(|c| c.total).max().unwrap_or_default();
    let longest = longest.as_secs_f64().max(0.001);
    let mut out = String::from(
        "<div class=title><h3>Latest requests</h3><p><i class=wait></i>until first token<i class=write></i>writing</p></div>\
<div class=scroll><table><tr><th>When</th><th>Messages</th><th>Context</th><th>Removed</th><th>Time</th></tr>",
    );
    for c in &stats.recent {
        let total = c.total.as_secs_f64();
        let bar = c.first_byte.map_or(String::new(), |first| {
            let wait = (first.as_secs_f64() / total.max(0.001) * 100.0).min(100.0);
            format!(
                "<span style=\"width:{:.0}%\"><i class=wait style=\"width:{wait:.0}%\"></i><i class=write style=\"width:{:.0}%\"></i></span>",
                total / longest * 100.0,
                100.0 - wait,
            )
        });
        out += &format!(
            "<tr><td>{}{}</td><td>{}</td><td>{}</td><td title=\"{} thoughts, {} repeats\">{}</td><td><div class=time><div>{bar}</div>{}</div></td></tr>",
            ago(c.at.elapsed().as_secs()),
            if c.ok { "" } else { " <em>failed</em>" },
            c.report.messages,
            thousands(c.report.estimate),
            c.report.thoughts_dropped,
            c.report.repeats_dropped,
            c.report.thoughts_dropped + c.report.repeats_dropped,
            seconds(c.total),
        );
    }
    out + "</table></div>"
}

pub fn render(stats: &Mutex<Stats>, upstream: &str) -> String {
    let facts = engine::facts(upstream);
    let stats = stats.lock().unwrap_or_else(|p| p.into_inner());
    let server = facts.first().map_or("down", |f| f.1.as_str());
    let pill = match server.strip_suffix(", up") {
        _ if server == "down" => "<i class=down></i>Model server is down".to_owned(),
        Some(name) => format!("<i></i>{} is up", escape(name)),
        None => "<i></i>Model server is up".to_owned(),
    };
    let mut body = format!("<p class=pill>{pill}</p>");
    body += &strip(&facts, stats.chats, stats.hints);
    body += &now(&stats);
    body += &latest(&stats);
    body += "<footer><a href=/health>Health</a><span>Reloads every 5 s</span></footer>";
    shell("Sarissio gateway status", 5, "wide", &body)
}
