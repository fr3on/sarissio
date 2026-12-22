//! Where chats come from. Each tool is read by its own `Source`; the program that sends
//! them does not care which.

use std::collections::BTreeMap;

use super::store::number;
use crate::claude::Store;
use crate::history::History;
use crate::jv::{self, text, Json};

/// A project a tool has on this computer, as told to the server.
pub(crate) struct Project {
    pub(crate) name: String,
    pub(crate) chats: i64,
    pub(crate) bytes: i64,
}

pub(crate) trait Source {
    /// The name the server knows the tool by.
    fn tool(&self) -> &'static str;
    fn projects(&self) -> Result<Vec<Project>, String>;
    /// The chats of the switched-on projects that the server does not have yet.
    /// `skip`: a chat the server already holds is not sent again, even if it changed.
    fn changed(&mut self, projects: &[String], stamps: &Json, skip: bool) -> Result<Vec<Outgoing>, String>;
}

/// A chat ready to send.
pub(crate) struct Outgoing {
    pub(crate) tool: &'static str,
    pub(crate) project: String,
    pub(crate) key: String,
    pub(crate) title: String,
    pub(crate) folder: String,
    pub(crate) stamp: String,
    pub(crate) rows: Vec<Json>,
}

impl Outgoing {
    pub(crate) fn json(self) -> Json {
        jv::obj([
            ("tool", jv::s(self.tool)),
            ("project", jv::s(self.project)),
            ("key", jv::s(self.key)),
            ("title", jv::s(self.title)),
            ("folder", jv::s(self.folder)),
            ("stamp", jv::s(self.stamp)),
            ("rows", Json::Array(self.rows)),
        ])
    }
}

fn row(uid: &str, date: &str, who: &str, body: &str) -> Json {
    jv::obj([
        ("uid", jv::s(uid)),
        ("date", jv::s(date)),
        ("who", jv::s(who)),
        ("body", jv::s(body)),
    ])
}

/// A short fingerprint, to tell whether a chat changed.
fn fingerprint(parts: &[Json]) -> String {
    let hash = parts.iter().map(jv::out).fold(0xcbf2_9ce4_8422_2325u64, |h, text| {
        text.bytes()
            .fold(h, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
    });
    format!("{}:{hash:x}", parts.len())
}

/// Claude Code's logs, copied into the program's own outbox first.
pub(crate) struct ClaudeCode<'a>(pub(crate) &'a Store);

impl Source for ClaudeCode<'_> {
    fn tool(&self) -> &'static str {
        "claude"
    }

    fn projects(&self) -> Result<Vec<Project>, String> {
        Ok(self
            .0
            .projects()?
            .iter()
            .filter(|p| number(p, "bytes") > 0)
            .map(|p| Project {
                name: text(p, "name").to_owned(),
                chats: number(p, "chats"),
                bytes: number(p, "bytes"),
            })
            .collect())
    }

    fn changed(&mut self, projects: &[String], stamps: &Json, skip: bool) -> Result<Vec<Outgoing>, String> {
        claude(self.0, projects, stamps, skip)
    }
}

/// opencode's database, read once for the round.
pub(crate) struct Opencode(BTreeMap<String, Vec<Outgoing>>);

impl Opencode {
    pub(crate) fn read(history: &History) -> Result<Opencode, String> {
        opencode(history).map(Opencode)
    }
}

impl Source for Opencode {
    fn tool(&self) -> &'static str {
        "opencode"
    }

    fn projects(&self) -> Result<Vec<Project>, String> {
        Ok(self
            .0
            .iter()
            .map(|(folder, chats)| {
                let bytes: usize = chats.iter().flat_map(|c| &c.rows).map(|r| text(r, "body").len()).sum();
                Project {
                    name: folder.clone(),
                    chats: chats.len() as i64,
                    bytes: bytes as i64,
                }
            })
            .collect())
    }

    fn changed(&mut self, projects: &[String], stamps: &Json, skip: bool) -> Result<Vec<Outgoing>, String> {
        Ok(std::mem::take(&mut self.0)
            .into_iter()
            .filter(|(folder, _)| projects.contains(folder))
            .flat_map(|(_, chats)| chats)
            .filter(|c| {
                let held = text(stamps, &format!("opencode/{}", c.key));
                held != c.stamp && (!skip || held.is_empty())
            })
            .collect())
    }
}

/// opencode's chats, by the folder they were held in.
fn opencode(history: &History) -> Result<BTreeMap<String, Vec<Outgoing>>, String> {
    let mut chats: Vec<Outgoing> = Vec::new();
    for p in history.pieces()? {
        if chats.last().is_none_or(|c| c.key != p.session) {
            chats.push(Outgoing {
                tool: "opencode",
                project: p.folder.clone(),
                key: p.session.clone(),
                title: p.title.clone(),
                folder: p.folder.clone(),
                stamp: String::new(),
                rows: Vec::new(),
            });
        }
        chats
            .last_mut()
            .expect("just pushed")
            .rows
            .push(row(&p.key, &p.date, p.who, &p.body));
    }
    let mut by_folder: BTreeMap<String, Vec<Outgoing>> = BTreeMap::new();
    for mut chat in chats {
        chat.stamp = fingerprint(&chat.rows);
        by_folder.entry(chat.project.clone()).or_default().push(chat);
    }
    Ok(by_folder)
}

/// The Claude Code chats of the named projects that the server does not have yet.
fn claude(outbox: &Store, projects: &[String], stamps: &Json, skip: bool) -> Result<Vec<Outgoing>, String> {
    if projects.is_empty() {
        return Ok(Vec::new());
    }
    outbox.import(projects, |_, _| {})?; // redacts, and reads only what changed
    let db = outbox.connect()?;
    let root = format!("{}/", outbox.projects.display());
    let mut out = Vec::new();
    for project in projects {
        for f in db.query("select path, stamp from file where project = ?", &[project.into()])? {
            let key = f.text(0).strip_prefix(&root).unwrap_or(f.text(0)).to_owned();
            let held = text(stamps, &format!("claude/{key}"));
            if held == f.text(1) || (skip && !held.is_empty()) {
                continue;
            }
            let rows = db.query(
                "select uid, date, who, body, title, folder from msg where file = ? order by id",
                &[f.text(0).into()],
            )?;
            let (title, folder) = rows.first().map_or(("", ""), |r| (r.text(4), r.text(5)));
            out.push(Outgoing {
                tool: "claude",
                project: project.clone(),
                title: title.into(),
                folder: folder.into(),
                stamp: f.text(1).into(),
                rows: rows
                    .iter()
                    .map(|r| row(r.text(0), r.text(1), r.text(2), r.text(3)))
                    .collect(),
                key,
            });
        }
    }
    Ok(out)
}
