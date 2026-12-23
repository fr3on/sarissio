//! `/status.json`: the status page's facts for programs.

use std::sync::Mutex;

use sarissio_common::json::Json;

use crate::engine;
use crate::stats::Stats;

/// The same facts for programs.
pub fn render(stats: &Mutex<Stats>, upstream: &str, here: bool) -> String {
    fn number(n: impl ToString) -> Json {
        Json::Number(n.to_string())
    }
    fn object(fields: Vec<(&str, Json)>) -> Json {
        Json::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    }
    let server = engine::facts(upstream)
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
                ("agent", Json::String(a.agent.clone())),
                ("seconds", number(a.since.elapsed().as_secs())),
                ("messages", number(a.messages)),
                ("context", number(a.context)),
                ("removed", number(a.removed)),
                ("writing", Json::Bool(a.writing)),
            ])
        })
        .collect();
    let decisions = object(vec![
        ("running", number(stats.deciding)),
        ("total", number(stats.decisions)),
        (
            "ago",
            stats.decided.map_or(Json::Null, |at| number(at.elapsed().as_secs())),
        ),
    ]);
    let watched = stats
        .watched
        .iter()
        .filter(|_| here)
        .map(|w| {
            object(vec![
                ("ago", number(w.at.elapsed().as_secs())),
                ("command", Json::String(w.command.clone())),
                ("score", w.score.map_or(Json::Null, number)),
                ("secrets", Json::Bool(w.secrets)),
                ("flagged", Json::Bool(w.flagged)),
            ])
        })
        .collect();
    let mut out = String::new();
    object(vec![
        ("active", Json::Array(active)),
        ("server", Json::Array(server)),
        ("chats", number(stats.chats)),
        ("recent", Json::Array(recent)),
        ("decisions", decisions),
        ("watched", Json::Array(watched)),
    ])
    .write(&mut out);
    out
}
