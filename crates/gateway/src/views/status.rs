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

fn tile(label: &str, value: &str) -> String {
    format!("<div><p>{label}</p><b>{value}</b></div>")
}

pub fn render(stats: &Mutex<Stats>, upstream: &str) -> String {
    let facts = engine::facts(upstream);
    let stats = stats.lock().unwrap_or_else(|p| p.into_inner());
    let mut body = String::from("<section class=tiles>");
    for (label, value) in &facts {
        body += &tile(label, &escape(value));
    }
    body += &tile("Chat requests since start", &stats.chats.to_string());
    body += "</section><h3>Latest requests</h3>";
    if stats.recent.is_empty() {
        body += "<p class=empty>No requests yet.</p>";
    } else {
        body += "<div class=scroll><table><tr><th>When</th><th>Messages</th><th>Context (about)</th>\
<th>Thoughts removed</th><th>Repeats removed</th><th>First token</th><th>Total</th></tr>";
        for c in &stats.recent {
            body += &format!(
                "<tr><td>{}{}</td><td>{}</td><td>{}k</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                ago(c.at.elapsed().as_secs()),
                if c.ok { "" } else { " <em>failed</em>" },
                c.report.messages,
                c.report.estimate / 1000,
                c.report.thoughts_dropped,
                c.report.repeats_dropped,
                c.first_byte.map_or("-".into(), seconds),
                seconds(c.total),
            );
        }
        body += "</table></div>";
    }
    body += "<footer><a href=/health>Health</a><span>Reloads every 5 s</span></footer>";
    shell("Sarissio gateway status", 5, "wide", &body)
}
