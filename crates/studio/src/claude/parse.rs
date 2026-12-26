//! Claude Code's log format: which files there are and what a line in one says.

use std::fs;
use std::path::{Path, PathBuf};

use crate::jv::{self, list, text, truthy, Json};
use crate::redact::redact;

pub(super) fn folders(root: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    found.sort();
    found
}

/// Every log file under a folder, in order.
pub(super) fn logs(folder: &Path) -> Vec<PathBuf> {
    fn walk(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(t) if t.is_dir() => walk(&path, found),
                _ if path.extension().is_some_and(|e| e == "jsonl") => found.push(path),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, &mut found);
    found.sort();
    found
}

pub(super) fn block_text(content: Option<&Json>) -> String {
    match content {
        Some(Json::String(s)) => s.clone(),
        Some(Json::Array(blocks)) => blocks
            .iter()
            .filter(|b| matches!(b, Json::Object(_)))
            .map(|b| text(b, "text"))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// What you typed, without the reminders the tool adds to it.
pub(super) fn without_reminders(mut rest: &str) -> String {
    let mut out = String::new();
    let tag = |s: &str, open: &str| {
        let at = s.find(open)?;
        let end = at + s[at..].find('>')? + 1;
        Some((at, end))
    };
    while let Some((start, inner)) = tag(rest, "<system-reminder") {
        let Some((_, end)) = tag(&rest[inner..], "</system-reminder") else {
            break;
        };
        out.push_str(&rest[..start]);
        rest = &rest[inner + end..];
    }
    out.push_str(rest);
    out.trim().to_owned()
}

/// (block number, who, text) worth keeping from one log line.
pub(super) fn records(entry: &Json) -> Vec<(usize, &str, String)> {
    let kind = text(entry, "type");
    let mut found = Vec::new();
    let Some(message @ Json::Object(_)) = entry.get("message") else {
        return found;
    };
    let injected = ["isMeta", "isCompactSummary", "isVisibleInTranscriptOnly"];
    if !matches!(kind, "user" | "assistant") || injected.iter().any(|key| truthy(entry.get(key))) {
        return found;
    }
    let single;
    let blocks = match message.get("content") {
        Some(Json::String(s)) => {
            single = [jv::obj([("type", jv::s("text")), ("text", jv::s(s.clone()))])];
            &single[..]
        }
        _ => list(message, "content"),
    };
    for (n, block) in blocks.iter().enumerate() {
        match text(block, "type") {
            "text" => {
                let mut body = text(block, "text").to_owned();
                // Reminders, notifications and command output arrive dressed as your messages.
                if kind == "user" {
                    body = without_reminders(&body);
                    if ["<", "Caveat:", "This session is being continued"]
                        .iter()
                        .any(|p| body.starts_with(p))
                    {
                        continue;
                    }
                }
                found.push((n, kind, body));
            }
            "tool_use" => {
                let name = text(block, "name");
                let args = block.get("input").unwrap_or(&Json::Null);
                if name.starts_with("mcp__history") || name.starts_with("mcp__sarissio__memory") {
                    continue;
                }
                let said = match name {
                    "Bash" => format!("ran: {}", jv::head(&redact(text(args, "command")), 500)),
                    "Edit" | "Write" => {
                        let new = Some(text(args, "new_string"))
                            .filter(|s| !s.is_empty())
                            .unwrap_or(text(args, "content"));
                        let path = args.get("file_path").and_then(Json::as_str).unwrap_or("?");
                        format!("edited {path}\n{}", jv::head(&redact(new), 500))
                    }
                    "AskUserQuestion" => {
                        let asked: Vec<&str> = list(args, "questions").iter().map(|q| text(q, "question")).collect();
                        format!("asked you: {}", asked.join("; "))
                    }
                    _ => continue,
                };
                found.push((n, "tool", said));
            }
            "tool_result" if truthy(block.get("is_error")) => {
                let said = redact(&block_text(block.get("content")));
                found.push((n, "error", format!("failed: {}", jv::tail(&said, 600))));
            }
            _ => {}
        }
    }
    found
}

/// [kind, weight, id]: u prompt, a reply, t tool, c large tool output, e error.
pub fn mark(who: &str, size: usize, id: &str, failed: bool) -> Json {
    let kind = if failed || who.ends_with("error") {
        "e"
    } else if who.ends_with("user") {
        "u"
    } else if who.ends_with("assistant") {
        "a"
    } else if size > 1200 {
        "c"
    } else {
        "t"
    };
    let weight = ((size as f64 / 1500.0).clamp(0.3, 1.0) * 100.0).round() / 100.0;
    Json::Array(vec![jv::s(kind), jv::n(weight), jv::s(id)])
}
