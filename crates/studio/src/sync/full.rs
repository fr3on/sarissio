//! Whole Claude Code session files, for computers that switched that on: enough to carry
//! a chat on somewhere else. Secrets are removed by pattern on both ends.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::claude::Store;
use crate::jv::{self, text, truthy, Json};
use crate::redact::redact;

/// Lines that only matter to the program that wrote them.
const DROP: [&str; 6] = [
    "api-request",
    "api-request-blob",
    "api-request-shape",
    "file-history-snapshot",
    "queue-operation",
    "cost-state",
];

/// A longer line would not fit in one message.
const LINE: usize = 6 << 20;

fn scrub(value: &mut Json) {
    match value {
        Json::String(s) => *s = redact(s),
        Json::Array(items) => items.iter_mut().for_each(scrub),
        Json::Object(fields) => {
            // Pictures and documents are large, and nothing can be removed from them.
            if fields
                .iter()
                .any(|(k, v)| k == "type" && matches!(v.as_str(), Some("image" | "document")))
            {
                *value = jv::obj([("type", jv::s("text")), ("text", jv::s("[image not synced]"))]);
                return;
            }
            fields.iter_mut().for_each(|(_, v)| scrub(v));
        }
        _ => {}
    }
}

/// One line of a session as it may leave the computer, or none.
pub(crate) fn clean(line: &str) -> Option<String> {
    let mut entry = Json::parse(line)?;
    if DROP.contains(&text(&entry, "type")) {
        return None;
    }
    scrub(&mut entry);
    Some(jv::out(&entry)).filter(|l| l.len() <= LINE)
}

fn root(store: &Store) -> PathBuf {
    store.db.with_file_name("synced")
}

/// A name that stays inside its folder.
fn safe(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.starts_with('.')
        && !name.contains(|c: char| c == '/' || c == '\\' || c.is_control())
}

fn private(path: &Path, append: bool) -> std::io::Result<fs::File> {
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .append(append)
        .truncate(!append)
        .mode(0o600)
        .open(path)
}

/// Keep one part of a session. The session appears when its last part has arrived.
pub(crate) fn receive(store: &Store, computer: &str, file: &Json) -> Result<(), String> {
    let (project, id) = (text(file, "project"), text(file, "id"));
    if ![computer, project, id].into_iter().all(safe) {
        return Err("a chat has a name that cannot be kept".into());
    }
    let folder = root(store).join(computer).join(project);
    let failed = |e: std::io::Error| format!("synced chats: {e}");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&folder)
        .map_err(failed)?;
    let part = folder.join(format!("{id}.part"));
    let first = truthy(file.get("first"));
    let mut out = private(&part, !first).map_err(failed)?;
    // Cleaned again here: the computer may run an older program that misses some.
    for line in text(file, "text").lines().filter_map(clean) {
        writeln!(out, "{line}").map_err(failed)?;
    }
    if truthy(file.get("last")) {
        fs::rename(&part, folder.join(format!("{id}.jsonl"))).map_err(failed)?;
        let about = jv::obj([
            ("stamp", jv::s(text(file, "stamp"))),
            ("title", jv::s(redact(text(file, "title")))),
            ("folder", jv::s(text(file, "folder"))),
            ("date", jv::s(text(file, "date"))),
        ]);
        private(&folder.join(format!("{id}.about")), false)
            .and_then(|mut f| f.write_all(jv::out(&about).as_bytes()))
            .map_err(failed)?;
    }
    Ok(())
}

fn entries(folder: &Path) -> Vec<(String, PathBuf)> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.file_name().to_str()?.to_owned(), e.path())))
        .collect()
}

/// Every session kept: (computer, project, id, what is known, its file).
fn kept(store: &Store) -> Vec<(String, String, String, Json, PathBuf)> {
    let mut found = Vec::new();
    for (computer, path) in entries(&root(store)) {
        for (project, path) in entries(&path) {
            for (name, path) in entries(&path) {
                let Some(id) = name.strip_suffix(".about") else {
                    continue;
                };
                let about = fs::read_to_string(&path).ok().and_then(|t| Json::parse(&t));
                if let Some(about) = about {
                    let file = path.with_extension("jsonl");
                    found.push((computer.clone(), project.clone(), id.to_owned(), about, file));
                }
            }
        }
    }
    found
}

/// What one computer already sent, so it sends only what changed.
pub(crate) fn stamps(store: &Store, computer: &str) -> Json {
    Json::Object(
        kept(store)
            .into_iter()
            .filter(|k| k.0 == computer)
            .map(|(_, project, id, about, _)| (format!("{project}/{id}"), jv::s(text(&about, "stamp"))))
            .collect(),
    )
}

pub(crate) fn forget(store: &Store, computer: &str, project: &str) -> Result<(), String> {
    if !(safe(computer) && safe(project)) {
        return Ok(());
    }
    match fs::remove_dir_all(root(store).join(computer).join(project)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("synced chats: {e}")),
        _ => Ok(()),
    }
}

/// For `sarissio import`, newest first.
pub fn list(store: &Store) -> Json {
    let mut chats: Vec<Json> = kept(store)
        .into_iter()
        .map(|(computer, project, id, about, file)| {
            jv::obj([
                ("id", jv::s(id)),
                ("computer", jv::s(computer)),
                ("project", jv::s(project)),
                ("title", jv::s(text(&about, "title"))),
                ("date", jv::s(text(&about, "date"))),
                ("bytes", jv::n(file.metadata().map_or(0, |m| m.len()))),
            ])
        })
        .collect();
    chats.sort_by(|a, b| text(b, "date").cmp(text(a, "date")));
    jv::obj([("chats", Json::Array(chats))])
}

pub fn read(store: &Store, id: &str) -> Option<Vec<u8>> {
    let found = kept(store).into_iter().find(|k| k.2 == id)?;
    fs::read(found.4).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_session_in_parts_without_secrets_until_forgotten() {
        let folder = std::env::temp_dir().join(format!("full-{}", std::process::id()));
        let store = Store {
            projects: folder.join("none"),
            db: folder.join("history.db"),
        };
        let secret = "q7Zk".repeat(2); // made up
        let send = |first: bool, last: bool, line: &str| {
            let file = jv::obj([
                ("project", jv::s("-w")),
                ("id", jv::s("s1")),
                ("first", Json::Bool(first)),
                ("last", Json::Bool(last)),
                ("stamp", jv::s("1:a")),
                ("text", jv::s(line)),
            ]);
            receive(&store, "mac", &file)
        };
        send(
            true,
            false,
            &format!(r#"{{"type":"user","message":{{"content":"sshpass -p {secret} ssh h"}}}}"#),
        )
        .unwrap();
        assert!(read(&store, "s1").is_none(), "not whole yet");
        send(
            false,
            true,
            "{\"type\":\"cost-state\"}\n{\"type\":\"assistant\",\"x\":[{\"type\":\"image\"}]}",
        )
        .unwrap();
        let said = String::from_utf8(read(&store, "s1").unwrap()).unwrap();
        assert!(!said.contains(&secret) && !said.contains("cost-state"), "{said}");
        assert!(said.contains("image not synced") && said.lines().count() == 2, "{said}");
        assert_eq!(text(&stamps(&store, "mac"), "-w/s1"), "1:a");
        assert!(receive(&store, "..", &Json::parse(r#"{"project":"p","id":"i"}"#).unwrap()).is_err());
        forget(&store, "mac", "-w").unwrap();
        assert!(read(&store, "s1").is_none());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
