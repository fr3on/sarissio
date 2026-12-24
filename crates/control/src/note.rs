//! Keeping a note of what was done from the app.

use sarissio_common::history;
use sarissio_common::json::Json;
use sarissio_common::jv::s;

use crate::paths::Paths;

/// Keep a note of what was done from the app, and how it went.
pub fn note(paths: &Paths, action: &str, args: &Json, result: &Json) {
    let text = |key: &str| args.get(key).and_then(Json::as_str).unwrap_or("");
    let what = match action {
        "control" => format!("{} {}", text("verb"), text("service")),
        "boot" => format!(
            "start at boot {}",
            if args.get("on") == Some(&Json::Bool(true)) {
                "on"
            } else {
                "off"
            }
        ),
        "update" if text("do") == "run" => "update".to_owned(),
        "update" if text("do") == "engine-run" => "engine update".to_owned(),
        "hub" if text("do") == "download" => format!("download {}", text("file")),
        "keys" if text("do") == "add" => format!("key added for {}", text("name")),
        "keys" if text("do") == "remove" => format!("key revoked for {}", text("name")),
        "apply" => {
            if args.get("rehearse") == Some(&Json::Bool(true)) {
                let outcome = if result.get("ok") == Some(&Json::Bool(true)) {
                    "old settings are back"
                } else {
                    "failed"
                };
                return history::add(
                    &paths.history,
                    "events",
                    vec![("what", s("rollback rehearsal")), ("outcome", s(outcome))],
                );
            }
            let mut settings = String::new();
            args.get("settings").unwrap_or(&Json::Null).write(&mut settings);
            format!("settings {settings}")
        }
        _ => return,
    };
    if result.get("busy").is_some() {
        return; // nothing was done: the app asks first
    }
    let outcome = match (result.get("error").and_then(Json::as_str), result.get("restored")) {
        (Some(error), _) => error.to_owned(),
        _ if result.get("started").is_some() => "started".to_owned(),
        (None, Some(_)) => "failed, the old settings are back".to_owned(),
        _ => "done".to_owned(),
    };
    history::add(
        &paths.history,
        "events",
        vec![("what", s(what)), ("outcome", s(outcome))],
    );
}
