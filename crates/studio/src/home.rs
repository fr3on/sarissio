//! `sarissio` on its own: whether the server answers, and what can be done.

use sarissio_common::json::Json;
use sarissio_common::jv;

use crate::ui::{self, say, Paint};
use crate::{bench, open, update};

const GROUPS: [(&str, &[(&str, &str)]); 3] = [
    (
        "Use",
        &[
            ("open <agent>", "claude, codex, opencode, aider"),
            ("config", "server, model, key"),
            ("sync", "send this computer's chats"),
            ("import claude", "bring a chat here from the server"),
            ("mcp", "chat history for agents"),
        ],
    ),
    (
        "Server",
        &[
            ("pull", "list or download models"),
            ("show", "what is known about a model"),
            ("serve", "the web app"),
            ("update", "look for a new version"),
        ],
    ),
    (
        "More",
        &[
            ("app", "the web app from another computer"),
            ("bench", "measure speed"),
            ("reset-account", "forgotten password"),
        ],
    ),
];

/// A figure from the gateway's status, by its name.
fn fact(status: &Json, name: &str) -> Option<String> {
    let found = jv::list(status, "server").iter().find_map(|row| match row {
        Json::Array(pair) if pair.first()?.as_str() == Some(name) => pair.get(1)?.as_str(),
        _ => None,
    })?;
    // It is printed to a terminal: no control characters.
    Some(found.replace(char::is_control, " "))
}

fn status(paint: Paint) {
    let saved = open::saved();
    let key = open::key(&saved);
    let found = bench::find(
        open::get(&saved, "server").as_deref(),
        open::get(&saved, "ca").as_deref(),
        key.as_deref(),
    );
    let server = match found {
        Ok(server) => server,
        Err(why) => {
            say(&format!("  {}   {}", paint.bold("Sarissio"), paint.bad("● no server")));
            say(&format!("  {}", paint.dim(&why.replace(char::is_control, " "))));
            say("  Say where it is: sarissio config set server https://SERVER:25601");
            return;
        }
    };
    say(&format!(
        "  {}   {}   {}",
        paint.bold("Sarissio"),
        paint.good("● running"),
        paint.dim(&server.url)
    ));
    // Only the computer the server is on can say which file is loaded.
    let loaded = update::control("models", "{}")
        .ok()
        .map(|m| {
            jv::text(&m, "loaded")
                .trim_end_matches(".rad")
                .replace(char::is_control, " ")
        })
        .filter(|name| !name.is_empty());
    let said = bench::read(&server.url, server.ca.as_deref(), key.as_deref(), "/status.json");
    let said = said.ok().and_then(|text| Json::parse(&text));
    let mut parts: Vec<String> = loaded.into_iter().collect();
    if let Some(status) = &said {
        if let Some(n) = fact(status, "Requests running") {
            parts.push(format!("{n} running"));
        }
        if let Some(share) = fact(status, "Context memory in use") {
            parts.push(format!("context {share}"));
        }
    }
    if !parts.is_empty() {
        say(&format!("  {}", paint.dim(&parts.join("  ·  "))));
    }
}

pub fn run() -> Result<(), String> {
    let paint = Paint::out();
    say("");
    status(paint);
    for (group, commands) in GROUPS {
        say(&format!("\n  {}", paint.dim(group)));
        ui::rows(paint, 14, commands);
    }
    say(&format!("\n  {}\n", paint.dim("sarissio help for every option")));
    Ok(())
}

const HELP: [(&str, &[(&str, &str)]); 3] = [
    (
        "Use",
        &[
            ("open <agent> [--model name]", "claude, codex, opencode or aider"),
            (
                "config [set name value]",
                "what `open` remembers: server, model, key, ca",
            ),
            ("sync --server url", "send this computer's chats; --once, --new-key"),
            ("sync --full [folder]", "whole chats of one project; --no-full stops"),
            ("import claude [id | --all]", "list full chats, or add them; --slim"),
            ("sync --install", "keep sending in the background, from login on"),
            ("sync --status | --uninstall", "the background sync"),
            ("mcp [--web]", "chat history for agents; --web adds error search"),
        ],
    ),
    (
        "On the server",
        &[
            ("pull [model]", "list the models, or download one"),
            ("show [model]", "what is known about a model"),
            ("serve --listen address:port", "the web app; --name host:port"),
            ("update [--install]", "look for a new version, or install it"),
        ],
    ),
    (
        "More",
        &[
            ("app [--ssh user@server]", "the web app here; --ssh-key, --port, --open"),
            ("bench [--server url]", "how fast a server is; --compare url"),
            ("reset-account", "forgotten password, on the app's computer"),
        ],
    ),
];

/// `sarissio help`: every command with its options.
pub fn help() {
    let paint = Paint::out();
    say(&format!("\n  {} sarissio <command>", paint.dim("usage:")));
    for (group, commands) in HELP {
        say(&format!("\n  {}", paint.dim(group)));
        ui::rows(paint, 29, commands);
    }
    say("");
}

const COMMANDS: [&str; 14] = [
    "import",
    "serve",
    "show",
    "open",
    "config",
    "update",
    "bench",
    "pull",
    "app",
    "mcp",
    "sync",
    "help",
    "sync-admin",
    "reset-account",
];

/// What to say about a command that does not exist.
pub fn unknown(typed: &str) -> String {
    let typed = typed.replace(char::is_control, " ");
    let close = COMMANDS.iter().map(|c| (distance(&typed, c), c)).min();
    let hint = match close {
        Some((d, c)) if d <= 2 && d < c.len() => format!("Did you mean: sarissio {c}"),
        _ => "sarissio help lists them.".into(),
    };
    format!("No command called {typed}.\n{hint}")
}

/// Letters to add, drop or change to turn one word into the other.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let changed = before + usize::from(x != *y);
            before = row[j + 1];
            row[j + 1] = changed.min(row[j] + 1).min(before + 1);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_the_command_meant() {
        assert!(unknown("hlep").ends_with("sarissio help"));
        assert!(unknown("opne").ends_with("sarissio open"));
        assert!(unknown("banana").ends_with("lists them."));
    }
}
