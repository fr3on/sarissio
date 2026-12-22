//! The pool page and search, over the history on this machine.

use crate::claude::Chat;
use crate::history::History;
use crate::jv::{self, text, Json};

/// The pool page and search, over the history on this machine.
pub(crate) fn pool(history: &History, action: &str, body: &Json) -> Result<Json, String> {
    match action {
        "search" => history.find(text(body, "query"), "", ("", ""), 30).map(|hits| {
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
        "read" => history.window(text(body, "id"), 12).map(|found| match found {
            None => jv::error("That record is gone."),
            Some((title, rows)) => {
                let rows = rows.into_iter().map(|r| {
                    jv::obj([
                        ("id", jv::s(r.id)),
                        ("date", jv::s(r.date)),
                        ("who", jv::s(r.who)),
                        ("text", jv::s(r.body)),
                    ])
                });
                jv::obj([("title", jv::s(title)), ("rows", Json::Array(rows.collect()))])
            }
        }),
        _ => Err("unknown action".into()),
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
