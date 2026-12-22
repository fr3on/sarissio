//! `/health` as a person sees it. Programs still get the model server's own answer.
//! It is open without the key, so it says no more than that answer does.

use sarissio_common::json::Json;

use super::{escape, shell};
use crate::engine;

/// The page, and whether the model server answered.
pub fn render(upstream: &str) -> (bool, String) {
    let answer = engine::get(upstream, "/health");
    let up = answer.is_some();
    let mut models = String::new();
    if let Some(Json::Object(list)) = answer
        .as_deref()
        .and_then(Json::parse)
        .as_ref()
        .and_then(|a| a.get("models"))
    {
        for (name, state) in list {
            let state = match state.as_str() {
                Some("resident") => "Loaded",
                Some(other) => other,
                None => "Unknown",
            };
            models += &format!("<li><span>{}</span><b>{}</b></li>", escape(name), escape(state));
        }
    }
    let (tone, word, note) = if up {
        ("ok", "Ready", "Your agents can connect.")
    } else {
        (
            "down",
            "Engine is down",
            "The gateway is running, but the model server does not answer.",
        )
    };
    let mut body = format!("<section class=state><i class={tone}></i><h2>{word}</h2><p>{note}</p></section>");
    if !models.is_empty() {
        body += &format!("<ul class=models>{models}</ul>");
    }
    body += "<footer><a href=/status>Open status</a><span>Checks again every 10 s</span></footer>";
    (up, shell("Sarissio gateway", 10, "narrow", &body))
}
