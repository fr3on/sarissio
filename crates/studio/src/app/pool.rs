//! The pool page and search, over the history on this machine.

use crate::claude::{Chat, Record};
use crate::history::History;
use crate::jv::{self, text, Json};

/// The pool page and search, over the history on this machine.
pub(crate) fn pool(history: &History, action: &str, body: &Json) -> Result<Json, String> {
    match action {
        // A project's own page asks for more: it keeps only the hits from its own chats.
        "search" => {
            let (project, limit) = (
                text(body, "project"),
                if body.get("project").is_some() { 200 } else { 30 },
            );
            history.find(text(body, "query"), project, ("", ""), limit)
        }
        .map(|hits| {
            let hits = hits.unwrap_or_default().into_iter().map(|h| {
                jv::obj([
                    ("id", jv::s(h.id)),
                    ("title", jv::s(h.title)),
                    ("folder", jv::s(h.folder)),
                    ("date", jv::s(h.date)),
                    ("who", jv::s(h.who)),
                    ("text", jv::s(h.snippet)),
                ])
            });
            jv::obj([("hits", Json::Array(hits.collect()))])
        }),
        "map" => history
            .chats()
            .map(|chats| jv::obj([("chats", Json::Array(chats.into_iter().map(chat_json).collect()))])),
        "read" => history.window(text(body, "id"), 12).map(transcript),
        "turn" => history.turn(text(body, "id")).map(transcript),
        "asks" => {
            let ids: Vec<&str> = match body.get("ids") {
                Some(Json::Array(ids)) => ids.iter().filter_map(Json::as_str).take(200).collect(),
                _ => Vec::new(),
            };
            history
                .starts(&ids)
                .map(|rows| jv::obj([("rows", Json::Array(rows.into_iter().map(row_json).collect()))]))
        }
        _ => Err("unknown action".into()),
    }
}

fn row_json(r: Record) -> Json {
    jv::obj([
        ("id", jv::s(r.id)),
        ("date", jv::s(r.date)),
        ("who", jv::s(r.who)),
        ("text", jv::s(r.body)),
    ])
}

fn transcript(found: Option<(String, Vec<Record>)>) -> Json {
    match found {
        None => jv::error("That record is gone."),
        Some((title, rows)) => jv::obj([
            ("title", jv::s(title)),
            ("rows", Json::Array(rows.into_iter().map(row_json).collect())),
        ]),
    }
}

fn chat_json(c: Chat) -> Json {
    jv::obj([
        ("source", jv::s(c.source)),
        ("project", jv::s(c.project)),
        ("title", jv::s(c.title)),
        ("id", jv::s(c.id)),
        ("records", jv::n(c.records)),
        ("errors", jv::n(c.errors)),
        ("subagents", jv::n(c.subagents)),
        ("date", jv::s(c.date)),
        ("dna", Json::Array(c.dna)),
    ])
}
