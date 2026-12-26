//! `sarissio import claude`: the full chats on the server, and adding one to Claude Code here.

use std::collections::HashSet;
use std::io::{IsTerminal as _, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use super::agent::{authority, call};
use crate::jv::{self, list, text, Json};
use crate::open;
use crate::ui::{say, Paint};

const USAGE: &str = "usage: sarissio import claude [--server url] [--ca file]   the chats on the server
       sarissio import claude ID [--slim]                      add one, in this folder
       sarissio import claude --all [--slim]                   add all, a folder a project in ~/chats
  --server  the web app, such as https://SERVER:25600; asked once
  --slim    shorten long command output, for a model that holds less";

/// Tool results that `--slim` leaves whole.
const WHOLE: usize = 20;

pub fn run(args: &[String]) -> Result<(), String> {
    let saved = open::saved();
    let (mut server, mut ca, mut slim) = (open::get(&saved, "app"), open::get(&saved, "ca"), false);
    let mut all = false;
    let mut words = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().cloned().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--server" => server = Some(value()?),
            "--ca" => ca = Some(value()?),
            "--slim" => slim = true,
            "--all" => all = true,
            _ => words.push(arg.as_str()),
        }
    }
    let wanted = match words[..] {
        ["claude"] => None,
        ["claude", id] if id.len() >= 4 => Some(id),
        _ => return Err(USAGE.into()),
    };
    let server = server.ok_or("Say where the web app is, once: --server https://SERVER:25600")?;
    let secure = server.starts_with("https://");
    let address = server
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_owned();
    let home = std::env::var("HOME").unwrap_or_default();
    let folder = PathBuf::from(&home).join(".local/share/sarissio");
    // On the server itself, its own authority.
    let own = PathBuf::from(&home).join(".config/sarissio/tls/ca.pem");
    let ca = ca.or_else(|| own.is_file().then(|| own.display().to_string()));
    let tls = match secure {
        true => Some(authority(&folder, &home, ca.as_deref())?),
        false => None,
    };
    let key = history_key(&saved)?;
    let ask = |path: &str| call(&address, tls.as_ref(), &key, "GET", path, "");
    let listed = Json::parse(&ask("/api/chats")?).ok_or("the server's answer was not understood")?;
    // Remembered once it has worked.
    let scheme = if secure { "https" } else { "http" };
    open::remember("app", &format!("{scheme}://{address}"))?;
    open::remember("history-key", &key)?;
    let chats = list(&listed, "chats");
    let shown = |t: &str| t.replace(char::is_control, " ");
    if all {
        if wanted.is_some() {
            return Err(USAGE.into());
        }
        return add_all(chats, &home, slim, |id| ask(&format!("/api/chats/{id}")));
    }
    let Some(wanted) = wanted else {
        let paint = Paint::out();
        say("");
        if chats.is_empty() {
            say("  No full chats yet. On a computer: sarissio sync --server URL --full");
        }
        for chat in chats {
            let id: String = text(chat, "id").chars().take(8).collect();
            let size = text_of(chat.get("bytes")).parse::<f64>().unwrap_or(0.0) / 1e6;
            say(&format!(
                "  {}  {}  {}",
                paint.bold(&shown(&id)),
                shown(text(chat, "title")),
                paint.dim(&format!(
                    "{} · {} · {size:.1} MB",
                    shown(text(chat, "computer")),
                    shown(&text(chat, "date").chars().take(10).collect::<String>())
                ))
            ));
        }
        // What to do next, and how to get more chats onto the server.
        let help = [
            ("add one, in this folder", "sarissio import claude <id>"),
            ("add all, under ~/chats", "sarissio import claude --all"),
            ("long chat, small model", "add --slim"),
            ("then carry on", "sarissio open claude --resume"),
        ];
        say("");
        for (what, how) in help {
            say(&format!("  {}  {how}", paint.dim(&format!("{what:<24}"))));
        }
        let more = "Missing a chat? Send its project from the computer that has it,";
        say(&format!("\n  {}", paint.dim(more)));
        say(&format!(
            "  {}",
            paint.dim("with the project switched on in the web app:")
        ));
        say(&format!(
            "  sarissio sync --server {scheme}://{address} --once --full <folder>\n"
        ));
        return Ok(());
    };
    let found: Vec<&Json> = chats.iter().filter(|c| text(c, "id").starts_with(wanted)).collect();
    let [chat] = found[..] else {
        return Err(format!("{} chats start with {wanted}.", found.len()));
    };
    let id = checked(text(chat, "id"))?;
    let session = ask(&format!("/api/chats/{id}"))?;
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let here = here.to_str().ok_or("this folder's name is not text")?;
    let new = new_id()?;
    let out = rebuild(&session, &new, here, text(chat, "computer"), slim);
    keep(&home, here, &new, &out)?;
    say(&format!(
        "\n  Added, {:.1} MB. Carry it on with:\n\n  sarissio open claude --resume {new}\n",
        out.len() as f64 / 1e6
    ));
    Ok(())
}

/// The id goes into a path and an address.
fn checked(id: &str) -> Result<&str, String> {
    match !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        true => Ok(id),
        false => Err("that chat has a strange id".into()),
    }
}

/// Where Claude Code looks for the chats of a folder.
fn chats_of(home: &str, folder: &str) -> PathBuf {
    let slug: String = folder
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    PathBuf::from(home).join(".claude/projects").join(slug)
}

fn keep(home: &str, folder: &str, id: &str, session: &str) -> Result<(), String> {
    let projects = chats_of(home, folder);
    std::fs::create_dir_all(&projects).map_err(|e| e.to_string())?;
    let file = projects.join(format!("{id}.jsonl"));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)
        .and_then(|mut f| f.write_all(session.as_bytes()))
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// The name of the folder a session was in, safe to make here.
fn project_name(session: &str, otherwise: &str) -> String {
    let folder = session
        .lines()
        .filter_map(Json::parse)
        .map(|e| text(&e, "cwd").to_owned())
        .find(|f| !f.is_empty())
        .unwrap_or_default();
    let last = folder.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or(otherwise);
    let name: String = last
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    match name.trim_start_matches('.') {
        "" => otherwise.to_owned(),
        name => name.to_owned(),
    }
}

/// Every chat, under its own id, so that running this again adds only the new ones.
fn add_all(
    chats: &[Json],
    home: &str,
    slim: bool,
    fetch: impl Fn(&str) -> Result<String, String>,
) -> Result<(), String> {
    let paint = Paint::out();
    let (mut added, mut had) = (0, 0);
    say("");
    for chat in chats {
        let id = checked(text(chat, "id"))?;
        let session = fetch(id)?;
        let name = project_name(&session, "other");
        let folder = format!("{home}/chats/{name}");
        if chats_of(home, &folder).join(format!("{id}.jsonl")).exists() {
            had += 1;
            continue;
        }
        std::fs::create_dir_all(&folder).map_err(|e| format!("{folder}: {e}"))?;
        keep(
            home,
            &folder,
            id,
            &rebuild(&session, id, &folder, text(chat, "computer"), slim),
        )?;
        added += 1;
        let title = text(chat, "title").replace(char::is_control, " ");
        say(&format!("  {}  {title}", paint.bold(&format!("~/chats/{name}"))));
    }
    say(&format!("\n  Added {added}, {had} already here."));
    say(&format!(
        "  {}\n",
        paint.dim("carry one on: cd ~/chats/<name> && sarissio open claude --resume")
    ));
    Ok(())
}

fn text_of(number: Option<&Json>) -> &str {
    match number {
        Some(Json::Number(n)) => n,
        _ => "",
    }
}

/// From the environment or the saved settings; else asked for, without showing it.
fn history_key(saved: &[(String, String)]) -> Result<String, String> {
    let set = std::env::var("SARISSIO_HISTORY_KEY").ok();
    if let Some(key) = set
        .or_else(|| open::get(saved, "history-key"))
        .filter(|k| !k.trim().is_empty())
    {
        return Ok(key.trim().to_owned());
    }
    if std::io::stdin().is_terminal() {
        eprint!("Paste the history key from the app and press Enter (it stays hidden): ");
    }
    let echo = |how: &str| {
        std::process::Command::new("stty")
            .arg(how)
            .stderr(std::process::Stdio::null())
            .status()
    };
    let _ = echo("-echo");
    let mut key = String::new();
    let read = std::io::stdin().read_line(&mut key);
    let _ = echo("echo");
    eprintln!();
    read.map_err(|e| e.to_string())?;
    let key = key.trim().to_owned();
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("That is not a history key.".into());
    }
    Ok(key)
}

fn new_id() -> Result<String, String> {
    let hex = crate::auth::random_hex(16)?;
    let part = |from: usize, to: usize| &hex[from..to];
    Ok(format!(
        "{}-{}-4{}-a{}-{}",
        part(0, 8),
        part(8, 12),
        part(13, 16),
        part(17, 20),
        part(20, 32)
    ))
}

fn set(entry: &mut Json, name: &str, value: &str) {
    if entry.get(name).is_some() {
        entry.set(name, jv::s(value));
    }
}

fn short(said: &str) -> String {
    if said.chars().count() <= 1800 {
        return said.to_owned();
    }
    format!("{}\n[... shortened ...]\n{}", jv::head(said, 1000), jv::tail(said, 500))
}

fn shorten(value: &mut Json) {
    match value {
        Json::String(s) => *s = short(s),
        Json::Array(items) => items.iter_mut().for_each(shorten),
        Json::Object(fields) => fields
            .iter_mut()
            .filter(|f| f.0 != "type")
            .for_each(|f| shorten(&mut f.1)),
        _ => {}
    }
}

fn results(entry: &mut Json) -> Vec<&mut Json> {
    let Json::Object(fields) = entry else { return Vec::new() };
    let Some((_, Json::Object(message))) = fields.iter_mut().find(|f| f.0 == "message") else {
        return Vec::new();
    };
    let Some((_, Json::Array(blocks))) = message.iter_mut().find(|f| f.0 == "content") else {
        return Vec::new();
    };
    blocks.iter_mut().filter(|b| text(b, "type") == "tool_result").collect()
}

/// The session as a new one of this folder.
fn rebuild(session: &str, id: &str, folder: &str, computer: &str, slim: bool) -> String {
    let mut lines: Vec<Json> = session.lines().filter_map(Json::parse).collect();
    if slim {
        let ids: Vec<String> = lines
            .iter_mut()
            .flat_map(results)
            .map(|b| text(b, "tool_use_id").to_owned())
            .collect();
        let whole: HashSet<&String> = ids.iter().rev().take(WHOLE).collect();
        for entry in &mut lines {
            for block in results(entry) {
                if !whole.contains(&text(block, "tool_use_id").to_owned()) {
                    if let Json::Object(fields) = block {
                        fields
                            .iter_mut()
                            .filter(|f| f.0 == "content")
                            .for_each(|f| shorten(&mut f.1));
                    }
                }
            }
            // A second copy of the result, for the screen only.
            if entry.get("toolUseResult").is_some_and(|r| jv::out(r).len() > 2000) {
                entry.remove("toolUseResult");
            }
        }
    }
    let mut title = String::new();
    let mut out = String::new();
    for entry in &mut lines {
        set(entry, "sessionId", id);
        set(entry, "cwd", folder);
        if matches!(text(entry, "type"), "custom-title" | "ai-title") {
            let said = text(entry, "customTitle");
            title = if said.is_empty() { text(entry, "aiTitle") } else { said }.to_owned();
            if text(entry, "type") == "custom-title" {
                continue;
            }
        }
        out.push_str(&jv::out(entry));
        out.push('\n');
    }
    let title = if title.is_empty() { "chat" } else { &title };
    out.push_str(&jv::out(&jv::obj([
        ("type", jv::s("custom-title")),
        ("customTitle", jv::s(format!("{title} (from {computer})"))),
        ("sessionId", jv::s(id)),
    ])));
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_becomes_one_of_this_folder() {
        let long = "x".repeat(5000);
        let mut session = String::from(
            "{\"type\":\"user\",\"sessionId\":\"old\",\"cwd\":\"/a\"}\n{\"type\":\"custom-title\",\"customTitle\":\"Fix\"}\n",
        );
        for n in 0..=WHOLE {
            session += &format!(
                "{{\"type\":\"user\",\"message\":{{\"content\":[{{\"type\":\"tool_result\",\"tool_use_id\":\"t{n}\",\"content\":\"{long}\"}}]}}}}\n"
            );
        }
        let whole = rebuild(&session, "new", "/b", "mac", false);
        assert!(whole.contains(r#""sessionId":"new","cwd":"/b""#) && whole.contains("Fix (from mac)"));
        let slim = rebuild(&session, "new", "/b", "mac", true);
        assert_eq!(project_name(&session, "x"), "a");
        assert_eq!(project_name(r#"{"cwd":"/w/.."}"#, "x"), "x");
        assert_eq!(slim.matches("shortened").count(), 1);
        assert_eq!(new_id().unwrap().len(), 36);
    }
}
