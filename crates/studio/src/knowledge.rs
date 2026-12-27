//! What is known about each project: short facts the local model takes from its chats.
//!
//! A new fact waits until the person keeps it. Kept facts are written to one small file per
//! project, which the gateway can put in front of an agent working there.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::Duration;

use crate::claude::Store;
use crate::jv::{self, list, text, Json};
use crate::redact::redact;
use crate::sqlite::{Db, Row};

const SCHEMA: &str = "
create table if not exists fact(id integer primary key, project text, grp text, body text, state text,
    pinned integer default 0, tier text default 'core', replaces integer default 0, src text, date text);
create index if not exists fact_project on fact(project);
create table if not exists shared(project text primary key, on_ integer);
create table if not exists studied(project text, file text, upto integer, primary key(project, file));
";
pub(crate) const GROUPS: [&str; 6] = ["what", "decisions", "gotchas", "where", "run", "open"];
/// Characters of one chat given to the model at a time.
const CHUNK: usize = 30_000;
/// The longest fact worth keeping.
const LONGEST: usize = 240;

const PROMPT: &str = "You read part of a past chat between a developer and a coding agent working on one project. \
Write only facts that will still help in a later chat about this project. One per line, as:\n\
GROUP | fact | REPLACES\n\
GROUP is one of: what (what the project is), decisions, gotchas (traps and their fix), where (where things are), \
run (commands and steps that worked), open (left unfinished). The fact is one short sentence the chat itself states, \
with file names and commands between backticks. REPLACES is the number of a known fact below that this one changes, \
or 0. Do not repeat a known fact. No passwords, keys, emails, account numbers, money amounts or names of people or \
customers. At most 8 lines. If there is nothing worth keeping, write NONE.";

/// Where the files for the gateway are.
fn folder() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join(".local/share/agent-history/knowledge")
}

/// A name that is safe as a file name.
fn plain(project: &str) -> Result<&str, String> {
    let bad = project.is_empty() || project.starts_with('.') || project.contains(['/', '\\', '\0']);
    if bad {
        return Err("unknown project".into());
    }
    Ok(project)
}

fn open(store: &Store) -> Result<Db, String> {
    let db = store.connect()?;
    db.batch(SCHEMA)?;
    Ok(db)
}

/// The group a chat's folder belongs to: its last part, or General for quick chats that
/// were started without a folder of their own. The page groups the same way.
fn group_of(folder: &str) -> &str {
    let name = folder.rsplit('/').next().unwrap_or(folder);
    let dated = name
        .strip_prefix("scratch-")
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    if dated || name == "Default Project" {
        "General"
    } else {
        name
    }
}

/// The chats of a project, latest first.
fn files(db: &Db, project: &str) -> Result<Vec<Row>, String> {
    let mut rows = db.query(
        "select file, max(title), coalesce(nullif(max(folder), ''), max(project)), min(id), count(*), \
             sum(who like '%error'), max(date), max(id) from msg \
         where file not like '%/subagents/%' group by file order by max(date) desc",
        &[],
    )?;
    rows.retain(|r| group_of(r.text(2)) == project);
    Ok(rows)
}

fn session_of(file: &str) -> &str {
    file.strip_suffix(".jsonl").unwrap_or(file)
}

/// The page of one project: its numbers, sessions and facts.
pub(crate) fn page(store: &Store, project: &str) -> Result<Json, String> {
    let project = plain(project)?;
    let db = open(store)?;
    let mut titles = BTreeMap::new();
    for r in files(&db, project)? {
        titles.insert(
            session_of(r.text(0)).to_owned(),
            (r.text(1).to_owned(), format!("cc:{}", r.int(3))),
        );
    }
    let facts = db
        .query(
            "select id, grp, body, state, pinned, tier, replaces, src, date from fact \
             where project=? and state in ('pending', 'kept') order by pinned desc, id",
            &[project.into()],
        )?
        .iter()
        .map(|r| {
            let (title, chat) = titles.get(r.text(7)).cloned().unwrap_or_default();
            let old = (r.int(6) > 0)
                .then(|| db.query("select body from fact where id=?", &[r.int(6).into()]).ok())
                .flatten()
                .and_then(|rows| rows.first().map(|r| r.text(0).to_owned()));
            jv::obj([
                ("id", jv::n(r.int(0))),
                ("group", jv::s(r.text(1))),
                ("text", jv::s(r.text(2))),
                ("state", jv::s(r.text(3))),
                ("pinned", Json::Bool(r.int(4) != 0)),
                ("tier", jv::s(r.text(5))),
                ("replaces", jv::s(old.unwrap_or_default())),
                ("chat", jv::s(chat)),
                ("chat_title", jv::s(title)),
                ("date", jv::s(r.text(8))),
            ])
        })
        .collect();
    Ok(jv::obj([
        ("facts", Json::Array(facts)),
        ("share", Json::Bool(is_shared(&db, project)?)),
        ("sent", jv::s(sent(&db, project)?)),
        ("unread", jv::n(unread(&db, project)?.len())),
    ]))
}

/// The chats with something not yet read, oldest first: the file, its row and how far it was read.
fn unread(db: &Db, project: &str) -> Result<Vec<(Row, i64)>, String> {
    let mut out = Vec::new();
    for r in files(db, project)?.into_iter().rev() {
        let done = db.query(
            "select upto from studied where project=? and file=?",
            &[project.into(), r.text(0).into()],
        )?;
        let done = done.first().map_or(0, |r| r.int(0));
        if r.int(7) > done {
            out.push((r, done));
        }
    }
    Ok(out)
}

fn is_shared(db: &Db, project: &str) -> Result<bool, String> {
    let rows = db.query("select on_ from shared where project=?", &[project.into()])?;
    Ok(rows.first().is_some_and(|r| r.int(0) != 0))
}

/// For the list of projects: how many facts each has kept and waiting, and whether it is shared.
pub(crate) fn counts(store: &Store) -> Result<Json, String> {
    let db = open(store)?;
    let rows = db.query(
        "select f.project, sum(f.state='kept'), sum(f.state='pending'), coalesce(max(s.on_), 0), \
         (select body from fact a where a.project = f.project and a.state='kept' and a.grp='what' order by pinned desc, id desc limit 1) \
         from fact f left join shared s on s.project = f.project group by f.project",
        &[],
    )?;
    let one = |r: &Row| {
        jv::obj([
            ("name", jv::s(r.text(0))),
            ("kept", jv::n(r.int(1))),
            ("waiting", jv::n(r.int(2))),
            ("shared", Json::Bool(r.int(3) != 0)),
            ("about", jv::s(r.text(4))),
        ])
    };
    Ok(jv::obj([("projects", Json::Array(rows.iter().map(one).collect()))]))
}

/// Exactly what an agent is given at the start: kept facts that are always sent.
fn sent(db: &Db, project: &str) -> Result<String, String> {
    let rows = db.query(
        "select grp, body from fact where project=? and state='kept' and tier='core' order by pinned desc, id",
        &[project.into()],
    )?;
    let mut out = String::new();
    let heads = [
        "What it is",
        "Decisions",
        "Gotchas",
        "Where things are",
        "How to run",
        "Still open",
    ];
    for (group, head) in GROUPS.iter().zip(heads) {
        let lines: Vec<&str> = rows.iter().filter(|r| r.text(0) == *group).map(|r| r.text(1)).collect();
        if !lines.is_empty() {
            out += &format!("{head}:\n- {}\n", lines.join("\n- "));
        }
    }
    let held = db.query(
        "select count(*) from fact where project=? and state='kept' and tier<>'core'",
        &[project.into()],
    )?;
    let held = held.first().map_or(0, |r| r.int(0));
    if held > 0 {
        out += &format!("{held} more facts are kept and not listed here. The project_knowledge tool gives them; pass a query to find some.\n");
    }
    if !out.is_empty() {
        out = format!("Known about the project {project}, from earlier chats. Verify against the files.\n{out}");
    }
    Ok(out)
}

/// Keep the gateway's file the same as what would be sent.
fn publish(db: &Db, project: &str) -> Result<(), String> {
    let path = folder().join(format!("{project}.md"));
    let io = |e: std::io::Error| format!("knowledge file: {e}");
    let body = if is_shared(db, project)? {
        sent(db, project)?
    } else {
        String::new()
    };
    if body.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(e)),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(folder()).map_err(io)?;
    std::fs::write(path, body).map_err(io)
}

/// One change by the person: keep, dismiss, edit, pin, send always or only when asked, or share.
pub(crate) fn change(store: &Store, project: &str, body: &Json) -> Result<Json, String> {
    let project = plain(project)?;
    let db = open(store)?;
    // All or nothing: a failure part way leaves every fact as it was.
    db.batch("begin immediate")?;
    let before = match apply(&db, project, body) {
        Ok(before) => before,
        Err(e) => {
            db.batch("rollback")?;
            return Err(e);
        }
    };
    db.batch("commit")?;
    publish(&db, project)?;
    Ok(jv::obj([("before", Json::Array(before))]))
}

fn number(value: Option<&Json>) -> i64 {
    match value {
        Some(Json::Number(n)) => n.parse().unwrap_or(0),
        _ => 0,
    }
}

/// A fact as it is now, so that a change can be taken back.
fn held(db: &Db, project: &str, id: i64) -> Result<Option<Json>, String> {
    let rows = db.query(
        "select state, tier, pinned from fact where id=? and project=?",
        &[id.into(), project.into()],
    )?;
    Ok(rows.first().map(|r| {
        jv::obj([
            ("id", jv::n(id)),
            ("state", jv::s(r.text(0))),
            ("tier", jv::s(r.text(1))),
            ("pinned", Json::Bool(r.int(2) != 0)),
        ])
    }))
}

/// Make the change to one fact (`id`) or to many (`ids`), and give back what they were.
fn apply(db: &Db, project: &str, body: &Json) -> Result<Vec<Json>, String> {
    let verb = text(body, "do");
    if verb == "share" {
        let on = i64::from(matches!(body.get("on"), Some(Json::Bool(true))));
        db.query(
            "insert or replace into shared(project, on_) values (?,?)",
            &[project.into(), on.into()],
        )?;
        return Ok(Vec::new());
    }
    if verb == "restore" {
        for row in list(body, "rows") {
            let (state, tier) = (text(row, "state"), text(row, "tier"));
            if !["pending", "kept", "dismissed", "replaced"].contains(&state) || !["core", "mcp"].contains(&tier) {
                return Err("unknown change".into());
            }
            let pinned = i64::from(matches!(row.get("pinned"), Some(Json::Bool(true))));
            db.query(
                "update fact set state=?, tier=?, pinned=? where id=? and project=?",
                &[
                    state.into(),
                    tier.into(),
                    pinned.into(),
                    number(row.get("id")).into(),
                    project.into(),
                ],
            )?;
        }
        return Ok(Vec::new());
    }
    let mut ids: Vec<i64> = list(body, "ids").iter().map(|n| number(Some(n))).collect();
    if ids.is_empty() {
        ids.push(number(body.get("id")));
    }
    // Oldest first: a fact that changes another waiting one is kept after it, so it wins.
    ids.sort_unstable();
    let mut before = Vec::new();
    for id in ids {
        let Some(was) = held(db, project, id)? else {
            continue;
        };
        let fact = [id.into(), project.into()];
        match verb {
            "keep" => {
                // One replaced by an earlier keep of the same batch stays replaced.
                if text(&was, "state") != "pending" {
                    continue;
                }
                let asked = if text(body, "tier") == "mcp" { "mcp" } else { "core" };
                let (mut tier, mut pinned) = (asked, false);
                // What it changes goes away with it, and it takes that one's place.
                let old = db.query("select replaces from fact where id=? and project=?", &fact)?;
                if let Some(old) = old.first().map(|r| r.int(0)) {
                    if let Some(old) = held(db, project, old)? {
                        if text(&old, "state") == "kept" {
                            if text(&old, "tier") == "core" {
                                tier = "core";
                            }
                            pinned = matches!(old.get("pinned"), Some(Json::Bool(true)));
                        }
                        before.push(old);
                    }
                    db.query(
                        "update fact set state='replaced' where id=? and project=?",
                        &[old.into(), project.into()],
                    )?;
                }
                db.query(
                    "update fact set state='kept', tier=?, pinned=? where id=? and project=?",
                    &[tier.into(), i64::from(pinned).into(), id.into(), project.into()],
                )?;
            }
            "dismiss" | "remove" => {
                db.query("update fact set state='dismissed' where id=? and project=?", &fact)?;
            }
            "core" => {
                db.query("update fact set tier='core' where id=? and project=?", &fact)?;
            }
            "demand" => {
                db.query("update fact set tier='mcp', pinned=0 where id=? and project=?", &fact)?;
            }
            "pin" => {
                db.query(
                    "update fact set pinned=1-pinned, tier='core' where id=? and project=?",
                    &fact,
                )?;
            }
            "tier" => {
                db.query(
                    "update fact set tier=case tier when 'core' then 'mcp' else 'core' end, pinned=0 where id=? and project=?",
                    &fact,
                )?;
            }
            "edit" => {
                let new = redact(text(body, "text").trim());
                if new.is_empty() || new.len() > LONGEST * 2 || new.contains('\n') {
                    return Err("A fact is one short line.".into());
                }
                db.query(
                    "update fact set body=? where id=? and project=?",
                    &[(&new).into(), id.into(), project.into()],
                )?;
            }
            _ => return Err("unknown change".into()),
        }
        before.push(was);
    }
    Ok(before)
}

/// One exchange with the engine on this machine. HTTP/1.0, so that the answer arrives whole.
fn engine(method: &str, path: &str, body: &str) -> Result<Json, String> {
    let address = std::env::var("SARISSIO_ENGINE").unwrap_or_else(|_| "127.0.0.1:25603".into());
    let io = |e: std::io::Error| format!("The model cannot be reached: {e}");
    let mut stream = TcpStream::connect(&address).map_err(io)?;
    stream.set_read_timeout(Some(Duration::from_secs(900))).map_err(io)?;
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .map_err(io)?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply).map_err(io)?;
    reply
        .split_once("\r\n\r\n")
        .and_then(|(_, b)| Json::parse(b))
        .ok_or_else(|| "The model gave no answer.".into())
}

/// Ask the model the engine serves.
fn ask(system: &str, user: &str) -> Result<String, String> {
    let served = engine("GET", "/v1/models", "")?;
    let model = list(&served, "data")
        .first()
        .map(|m| text(m, "id").to_owned())
        .ok_or("No model is loaded.")?;
    let message = |role: &str, content: &str| jv::obj([("role", jv::s(role)), ("content", jv::s(content))]);
    let body = jv::out(&jv::obj([
        ("model", jv::s(model)),
        ("reasoning_effort", jv::s("low")),
        ("max_tokens", jv::n(3000)),
        (
            "messages",
            Json::Array(vec![message("system", system), message("user", user)]),
        ),
    ]));
    let answer = engine("POST", "/v1/chat/completions", &body)?;
    let choice = list(&answer, "choices").first().and_then(|c| c.get("message"));
    choice
        .map(|m| text(m, "content").to_owned())
        .ok_or_else(|| "The model gave no answer.".into())
}

/// The facts in the model's answer: group, text and the number of the fact it changes.
fn read_facts(answer: &str) -> Vec<(&str, String, i64)> {
    answer
        .lines()
        .filter_map(|line| {
            let mut parts = line.trim().trim_start_matches("- ").split('|').map(str::trim);
            let group = parts.next()?;
            let group = GROUPS.iter().find(|g| g.eq_ignore_ascii_case(group))?;
            let rest: Vec<&str> = parts.collect();
            let number = rest.last().and_then(|n| n.parse().ok());
            let words = if number.is_some() {
                &rest[..rest.len() - 1]
            } else {
                &rest[..]
            };
            let body = redact(&words.join(" | "));
            let fine = !body.is_empty() && body.len() <= LONGEST && !body.to_lowercase().contains("redacted");
            fine.then_some((*group, body, number.unwrap_or(0)))
        })
        .collect()
}

/// How far a reading is: the pieces sent to the model, and the chat they are from.
#[derive(Default)]
pub(crate) struct Step {
    pub(crate) done: usize,
    pub(crate) total: usize,
    pub(crate) chat: String,
    pub(crate) chat_at: usize,
    pub(crate) chats: usize,
    pub(crate) added: i64,
}

/// What is new in one chat, cut into the pieces the model is given.
/// Each piece, with the last row it holds, so that reading can go on from there.
fn pieces(db: &Db, file: &str, after: i64) -> Result<Vec<(String, i64)>, String> {
    let mut parts = vec![(String::new(), after)];
    for r in db.query(
        "select who, body, id from msg where file=? and id>? order by id",
        &[file.into(), after.into()],
    )? {
        let who = r.text(0);
        let most = if who.ends_with("tool") || who.ends_with("error") {
            250
        } else {
            1500
        };
        let line = format!("{who}: {}\n", jv::head(r.text(1), most));
        if parts.last().is_some_and(|p| p.0.len() + line.len() > CHUNK) {
            parts.push((String::new(), 0));
        }
        let part = parts.last_mut().expect("never empty");
        part.0.push_str(&line);
        part.1 = r.int(2);
    }
    parts.retain(|p| !p.0.is_empty());
    Ok(parts)
}

/// Read what is new in the project's chats and add what it teaches as facts waiting for review.
/// `progress` is told before each piece, and ends the reading there by answering false.
pub(crate) fn study(store: &Store, project: &str, mut progress: impl FnMut(&Step) -> bool) -> Result<i64, String> {
    let project = plain(project)?;
    let db = open(store)?;
    let mut todo = Vec::new();
    for (r, done) in unread(&db, project)? {
        let parts = pieces(&db, r.text(0), done)?;
        let title = r.text(1).to_owned();
        todo.push((r.text(0).to_owned(), title, parts, r.int(7), r.text(6).to_owned()));
    }
    let mut step = Step {
        total: todo.iter().map(|t| t.2.len()).sum(),
        chats: todo.len(),
        ..Step::default()
    };
    let mut added = 0;
    for (i, (file, title, parts, upto, date)) in todo.iter().enumerate() {
        step.chat_at = i + 1;
        step.chat.clone_from(title);
        for (part, last) in parts {
            // Stopped: the next reading goes on from the last piece finished.
            if !progress(&step) {
                return Ok(added);
            }
            let known = db.query(
                "select id, body from fact where project=? and state in ('kept', 'pending') order by id desc limit 60",
                &[project.into()],
            )?;
            let numbered: String = known.iter().map(|r| format!("{}. {}\n", r.int(0), r.text(1))).collect();
            let answer = ask(PROMPT, &format!("Known facts:\n{numbered}\nChat:\n{}", redact(part)))?;
            for (group, body, number) in read_facts(&answer) {
                if known.iter().any(|r| r.text(1).eq_ignore_ascii_case(&body)) {
                    continue;
                }
                let replaces = if known.iter().any(|r| r.int(0) == number) {
                    number
                } else {
                    0
                };
                db.query(
                    "insert into fact(project, grp, body, state, replaces, src, date) values (?,?,?,'pending',?,?,?)",
                    &[
                        project.into(),
                        group.into(),
                        (&body).into(),
                        replaces.into(),
                        session_of(file).into(),
                        date.into(),
                    ],
                )?;
                added += 1;
            }
            db.query(
                "insert or replace into studied(project, file, upto) values (?,?,?)",
                &[project.into(), file.into(), (*last).into()],
            )?;
            step.done += 1;
            step.added = added;
        }
        db.query(
            "insert or replace into studied(project, file, upto) values (?,?,?)",
            &[project.into(), file.into(), (*upto).into()],
        )?;
    }
    progress(&step);
    Ok(added)
}

/// Kept facts of a project for an agent that asks, including those not sent at the start.
pub(crate) fn told(store: &Store, project: &str, query: &str) -> Result<String, String> {
    let project = plain(project)?;
    let db = open(store)?;
    if !is_shared(&db, project)? {
        return Ok("Nothing is shared for this project.".into());
    }
    found(&db, project, query)
}

/// The most facts one reply to an agent holds.
const REPLY: usize = 100;

/// Kept facts that have every word of the query, newest first.
fn found(db: &Db, project: &str, query: &str) -> Result<String, String> {
    let rows = db.query(
        "select grp, body from fact where project=? and state='kept' order by pinned desc, id desc",
        &[project.into()],
    )?;
    let query = query.to_lowercase();
    let matching: Vec<&Row> = rows
        .iter()
        .filter(|r| {
            let line = format!("{} {}", r.text(0), r.text(1)).to_lowercase();
            query.split_whitespace().all(|word| line.contains(word))
        })
        .collect();
    let mut out: String = matching
        .iter()
        .take(REPLY)
        .map(|r| format!("{}: {}\n", r.text(0), r.text(1)))
        .collect();
    if matching.len() > REPLY {
        out += &format!(
            "{} more. Ask again with a query to narrow this.\n",
            matching.len() - REPLY
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_facts_change_at_once_and_can_be_taken_back() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        db.batch(SCHEMA).unwrap();
        for (project, state, replaces) in [("p", "pending", 0), ("p", "pending", 1), ("other", "pending", 0)] {
            db.query(
                "insert into fact(project, grp, body, state, replaces) values (?, 'what', 'x', ?, ?)",
                &[project.into(), state.into(), i64::from(replaces).into()],
            )
            .unwrap();
        }
        let states = |db: &Db| {
            db.query("select state || ':' || tier from fact order by id", &[])
                .unwrap()
                .iter()
                .map(|r| r.text(0).to_owned())
                .collect::<Vec<_>>()
        };
        // Newest first from the page, and one of another project slipped in.
        let body = Json::parse(r#"{"do":"keep","tier":"mcp","ids":[2,1,3]}"#).unwrap();
        let before = apply(&db, "p", &body).unwrap();
        assert_eq!(states(&db), ["replaced:mcp", "kept:mcp", "pending:core"]);
        let undo = jv::obj([
            ("do", jv::s("restore")),
            ("rows", Json::Array(before.into_iter().rev().collect())),
        ]);
        apply(&db, "p", &undo).unwrap();
        assert_eq!(states(&db), ["pending:core", "pending:core", "pending:core"]);
    }

    #[test]
    fn a_changed_fact_keeps_its_place_and_replies_are_bounded() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        db.batch(SCHEMA).unwrap();
        db.batch(
            "insert into fact(project, grp, body, state, pinned, tier) values ('p','run','old way','kept',1,'core');
             insert into fact(project, grp, body, state, replaces) values ('p','run','new way','pending',1);",
        )
        .unwrap();
        let rows = |db: &Db| {
            db.query(
                "select state || ':' || tier || ':' || pinned from fact order by id",
                &[],
            )
            .unwrap()
            .iter()
            .map(|r| r.text(0).to_owned())
            .collect::<Vec<_>>()
        };
        let before = apply(
            &db,
            "p",
            &Json::parse(r#"{"do":"keep","tier":"mcp","ids":[2]}"#).unwrap(),
        )
        .unwrap();
        assert_eq!(rows(&db), ["replaced:core:1", "kept:core:1"]);
        let undo = jv::obj([("do", jv::s("restore")), ("rows", Json::Array(before))]);
        apply(&db, "p", &undo).unwrap();
        assert_eq!(rows(&db), ["kept:core:1", "pending:core:0"]);
        for i in 0..150 {
            db.query(
                "insert into fact(project, grp, body, state, tier) values ('p','what',?,'kept','mcp')",
                &[(&format!("thing {i}")).into()],
            )
            .unwrap();
        }
        assert!(found(&db, "p", "").unwrap().contains("51 more"));
        assert_eq!(found(&db, "p", "THING 149").unwrap(), "what: thing 149\n");
        assert!(sent(&db, "p").unwrap().contains("150 more facts"));
    }

    #[test]
    fn the_answer_is_read_line_by_line_and_junk_is_left_out() {
        let answer =
            "NONE\n- decisions | Prices are in cents | 0\nRun | `make` builds | it | 7\nother | x | 0\nwhere | | 0";
        assert_eq!(
            read_facts(answer),
            vec![
                ("decisions", "Prices are in cents".to_owned(), 0),
                ("run", "`make` builds | it".to_owned(), 7)
            ]
        );
        assert_eq!(group_of("/a/scratch-2026-12-16-cd1"), "General");
        assert_eq!(group_of("/a/scratch-tool"), "scratch-tool");
        assert!(plain("../x").is_err() && plain("").is_err() && plain("web-shop").is_ok());
    }
}
