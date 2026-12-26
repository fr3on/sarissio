//! The computer's side of full chats: the session files of the switched-on projects.

use std::path::Path;

use super::full::clean;
use crate::jv::{self, text, truthy, Json};

/// What one message carries of a session.
const PART: usize = 2 << 20;

/// Title, folder and last date, read from the lines themselves.
fn about(lines: &[String]) -> (String, String, String) {
    let (mut named, mut made, mut asked) = (String::new(), String::new(), String::new());
    let (mut folder, mut date) = (String::new(), String::new());
    for entry in lines.iter().filter_map(|l| Json::parse(l)) {
        match text(&entry, "type") {
            "custom-title" => named = text(&entry, "customTitle").to_owned(),
            "ai-title" => made = text(&entry, "aiTitle").to_owned(),
            "user" if asked.is_empty() && !truthy(entry.get("isMeta")) => {
                let said = entry.get("message").and_then(|m| m.get("content")?.as_str());
                asked = said.filter(|s| !s.starts_with('<')).unwrap_or("").to_owned();
            }
            _ => {}
        }
        if folder.is_empty() {
            folder = text(&entry, "cwd").to_owned();
        }
        if !text(&entry, "timestamp").is_empty() {
            date = text(&entry, "timestamp").to_owned();
        }
    }
    let title = [named, made, asked].into_iter().find(|t| !t.is_empty());
    let title: String = title.unwrap_or_default().chars().take(80).collect();
    (title.replace(char::is_control, " "), folder, date)
}

/// Send every session of `projects` that the server lacks; returns how many were sent.
/// `held` is what it has, as `project/id` and a stamp.
pub(crate) fn send(
    root: &Path,
    projects: &[String],
    held: &Json,
    skip: bool,
    mut post: impl FnMut(Json) -> Result<(), String>,
) -> Result<usize, String> {
    let mut sent = 0;
    for project in projects {
        let Ok(files) = std::fs::read_dir(root.join(project)) else {
            continue;
        };
        for path in files.flatten().map(|f| f.path()) {
            let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if path.extension().is_none_or(|e| e != "jsonl") || id.is_empty() {
                continue;
            }
            let Ok(info) = path.metadata() else { continue };
            let changed = info
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            let stamp = format!("{changed}:{}", info.len());
            let have = text(held, &format!("{project}/{id}"));
            if have == stamp || (skip && !have.is_empty()) {
                continue;
            }
            let Ok(raw) = std::fs::read(&path) else { continue };
            let lines: Vec<String> = String::from_utf8_lossy(&raw).lines().filter_map(clean).collect();
            if lines.is_empty() {
                continue;
            }
            let (title, folder, date) = about(&lines);
            let mut first = true;
            let mut rest = &lines[..];
            while !rest.is_empty() {
                let mut size = 0;
                let count = rest
                    .iter()
                    .take_while(|l| {
                        size += l.len() + 1;
                        size <= PART
                    })
                    .count()
                    .max(1);
                let (part, after) = rest.split_at(count);
                post(jv::obj([
                    ("project", jv::s(project.clone())),
                    ("id", jv::s(id)),
                    ("first", Json::Bool(first)),
                    ("last", Json::Bool(after.is_empty())),
                    ("stamp", jv::s(stamp.clone())),
                    ("title", jv::s(title.clone())),
                    ("folder", jv::s(folder.clone())),
                    ("date", jv::s(date.clone())),
                    ("text", jv::s(part.join("\n"))),
                ]))?;
                (first, rest) = (false, after);
            }
            sent += 1;
        }
    }
    Ok(sent)
}
