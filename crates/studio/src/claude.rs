//! Imported Claude Code chats: a private on-disk index, updated file by file.
//!
//! Kept: what you wrote, the answers, commands, edited paths, questions and the end of
//! errors. Left out: thinking, images, file contents and injected messages. Text is
//! redacted before it is stored.
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::jv::{self, list, text, truthy, Json};
use crate::redact::redact;
use crate::sqlite::{Db, Statement};

const CHUNK: usize = 1500;

const SCHEMA: &str = "
create table if not exists msg(id integer primary key, uid text unique, project text, file text,
    title text, folder text, date text, who text, body text);
create index if not exists msg_project on msg(project);
create index if not exists msg_file on msg(file);
create virtual table if not exists msg_fts using fts5(body, content='msg', content_rowid='id',
    tokenize='unicode61 remove_diacritics 2');
create trigger if not exists msg_add after insert on msg begin
    insert into msg_fts(rowid, body) values (new.id, new.body); end;
create trigger if not exists msg_del after delete on msg begin
    insert into msg_fts(msg_fts, rowid, body) values ('delete', old.id, old.body); end;
create table if not exists file(path text primary key, project text, stamp text);
";

/// One record near another, or found by a search.
pub struct Record {
    pub id: String,
    pub date: String,
    pub who: String,
    pub body: String,
}

pub struct Hit {
    pub id: String,
    pub title: String,
    pub folder: String,
    pub date: String,
    pub who: String,
    pub snippet: String,
}

/// One chat for the map.
#[derive(Default)]
pub struct Chat {
    pub source: &'static str,
    pub project: String,
    pub title: String,
    pub id: String,
    pub records: i64,
    pub errors: i64,
    pub subagents: i64,
    pub date: String,
    pub dna: Vec<Json>,
}

/// Where the logs are read from and the index is kept.
#[derive(Clone)]
pub struct Store {
    pub projects: PathBuf,
    pub db: PathBuf,
}

impl Store {
    pub fn from_env() -> Store {
        let home = std::env::var("HOME").unwrap_or_default();
        let path = |name: &str, default: &str| {
            std::env::var_os(name).map_or_else(|| Path::new(&home).join(default), PathBuf::from)
        };
        Store {
            projects: path("CLAUDE_PROJECTS", ".claude/projects"),
            db: path("HISTORY_DB", ".local/share/agent-history/history.db"),
        }
    }

    pub(crate) fn connect(&self) -> Result<Db, String> {
        let io = |e: std::io::Error| format!("history index: {e}");
        if let Some(folder) = self.db.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(folder)
                .map_err(io)?;
        }
        if !self.db.exists() {
            fs::OpenOptions::new()
                .write(true)
                .create(true)
                .mode(0o600)
                .open(&self.db)
                .map_err(io)?;
        }
        let db = Db::open(&self.db)?;
        db.wait(30_000);
        db.batch("pragma secure_delete = on")?; // deleted chats do not linger in the file
        db.batch(SCHEMA)?;
        Ok(db)
    }

    /// What can be imported, and what already is.
    pub fn projects(&self) -> Result<Vec<Json>, String> {
        let db = self.connect()?;
        let mut done: BTreeMap<String, i64> = db
            .query("select project, count(*) from msg group by project", &[])?
            .iter()
            .map(|r| (r.text(0).to_owned(), r.int(1)))
            .collect();
        let row = |name: &str, chats: usize, bytes: u64, records: i64| {
            jv::obj([
                ("name", jv::s(name)),
                ("chats", jv::n(chats)),
                ("bytes", jv::n(bytes)),
                ("records", jv::n(records)),
            ])
        };
        let mut found = Vec::new();
        for folder in folders(&self.projects) {
            let Some(name) = folder.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let files = logs(&folder);
            let chats = files.iter().filter(|f| f.parent() == Some(&folder)).count();
            let bytes: u64 = files.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum();
            if bytes > 0 {
                found.push(row(name, chats, bytes, done.remove(name).unwrap_or(0)));
            }
        }
        // Imported projects whose logs are gone can still be deleted.
        found.extend(done.iter().map(|(name, records)| row(name, 0, 0, *records)));
        Ok(found)
    }

    /// Import or update the named projects; returns the number of records added.
    pub fn import(&self, names: &[String], mut progress: impl FnMut(usize, usize)) -> Result<i64, String> {
        let known: HashMap<String, PathBuf> = folders(&self.projects)
            .into_iter()
            .filter_map(|p| Some((p.file_name()?.to_str()?.to_owned(), p)))
            .collect();
        let todo: Vec<(&String, PathBuf)> = names
            .iter()
            .filter_map(|name| Some((name, known.get(name)?)))
            .flat_map(|(name, folder)| logs(folder).into_iter().map(move |f| (name, f)))
            .collect();
        let db = self.connect()?;
        let count = || -> Result<i64, String> { Ok(db.query("select count(*) from msg", &[])?[0].int(0)) };
        let before = count()?;
        let mut insert =
            db.prepare("insert or ignore into msg(uid, project, file, date, who, body) values (?,?,?,?,?,?)")?;
        for (i, (project, path)) in todo.iter().enumerate() {
            progress(i, todo.len());
            // Removed while we were reading, or a name that is not text: leave it.
            let (Ok(info), Some(name)) = (path.metadata(), path.to_str()) else {
                continue;
            };
            let changed = info
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            let stamp = format!("{changed}:{}", info.len());
            let old = db.query("select stamp from file where path=?", &[name.into()])?;
            if old.first().is_some_and(|r| r.text(0) == stamp) {
                continue;
            }
            let Ok(file) = fs::File::open(path) else { continue };
            db.batch("begin immediate")?; // a file is stored whole or not at all
            let stored = read_file(&db, &mut insert, project, path, name, BufReader::new(file)).and_then(|()| {
                db.query(
                    "insert or replace into file values (?,?,?)",
                    &[name.into(), (*project).into(), (&stamp).into()],
                )
            });
            match stored {
                Ok(_) => db.batch("commit")?,
                Err(e) => {
                    let _ = db.batch("rollback");
                    return Err(e);
                }
            }
        }
        progress(todo.len(), todo.len());
        Ok(count()? - before)
    }

    pub fn delete(&self, project: &str) -> Result<(), String> {
        let db = self.connect()?;
        db.batch("begin immediate")?;
        db.query("delete from msg where project=?", &[project.into()])?;
        db.query("delete from file where project=?", &[project.into()])?;
        db.batch("commit")?;
        db.batch("insert into msg_fts(msg_fts) values ('optimize')")
    }

    /// One row per imported chat, its subagents included.
    pub fn chats(&self) -> Result<Vec<Chat>, String> {
        if !self.db.exists() {
            return Ok(Vec::new());
        }
        let db = self.connect()?;
        let mut marks: HashMap<String, Vec<Json>> = HashMap::new();
        for r in db.query("select id, file, who, length(body) from msg order by id", &[])? {
            let id = format!("cc:{}", r.int(0));
            marks
                .entry(r.text(1).to_owned())
                .or_default()
                .push(mark(r.text(2), r.int(3) as usize, &id, false));
        }
        let rows = db.query(
            "select project, file, max(title), max(folder), min(id), count(*), sum(who like '%error'), max(date), \
             sum(who like 'subagent%') from msg group by file",
            &[],
        )?;
        let mut order = Vec::new();
        let mut found: HashMap<String, Chat> = HashMap::new();
        for r in &rows {
            let (project, file, title, folder) = (r.text(0), r.text(1), r.text(2), r.text(3));
            let inside = file.split('/').any(|part| part == "subagents");
            let session = match file.find("/subagents/") {
                Some(at) => &file[..at],
                None => file.strip_suffix(".jsonl").unwrap_or(file),
            };
            let folder = if folder.is_empty() { project } else { folder };
            let id = format!("cc:{}", r.int(4));
            let chat = found.entry(session.to_owned()).or_insert_with(|| {
                order.push(session.to_owned());
                let source = if session.starts_with("opencode/") {
                    "opencode"
                } else {
                    "Claude Code"
                };
                Chat {
                    source,
                    project: folder.into(),
                    id: id.clone(),
                    ..Chat::default()
                }
            });
            if !inside {
                chat.dna = marks.remove(file).unwrap_or_default();
                (chat.title, chat.id, chat.project) = (title.into(), id, folder.into());
            }
            chat.records += r.int(5);
            chat.errors += r.int(6);
            chat.subagents += i64::from(r.int(8) > 0);
            if r.text(7) > chat.date.as_str() {
                chat.date = r.text(7).into();
            }
        }
        Ok(order.iter().filter_map(|session| found.remove(session)).collect())
    }

    /// Best first. `match_` is an FTS5 query.
    pub fn search(&self, match_: &str, folder: &str, limit: i64) -> Result<Vec<Hit>, String> {
        if !self.db.exists() {
            return Ok(Vec::new());
        }
        let like = format!("%{folder}%");
        let rows = self.connect()?.query(
            "select m.id, m.title, m.folder, m.date, m.who, snippet(msg_fts, 0, '', '', ' ... ', 60) \
             from msg_fts join msg m on m.id = msg_fts.rowid \
             where msg_fts match ? and coalesce(m.folder, '') like ? order by bm25(msg_fts) limit ?",
            &[match_.into(), (&like).into(), limit.into()],
        )?;
        Ok(rows
            .iter()
            .map(|r| Hit {
                id: format!("cc:{}", r.int(0)),
                title: r.text(1).into(),
                folder: r.text(2).into(),
                date: r.text(3).into(),
                who: r.text(4).into(),
                snippet: r.text(5).into(),
            })
            .collect())
    }

    /// The title and the records near one record of the same file.
    pub fn around(&self, number: i64, spread: i64) -> Result<Option<(String, Vec<Record>)>, String> {
        if !self.db.exists() {
            return Ok(None);
        }
        let db = self.connect()?;
        let hit = db.query("select file, title from msg where id=?", &[number.into()])?;
        let Some(hit) = hit.first() else { return Ok(None) };
        let mut rows = Vec::new();
        for (op, order, count) in [("<", "desc", spread), (">=", "asc", spread + 1)] {
            let sql =
                format!("select id, date, who, body from msg where file=? and id {op} ? order by id {order} limit ?");
            rows.extend(db.query(&sql, &[hit.text(0).into(), number.into(), count.into()])?);
        }
        rows.sort_by_key(|r| r.int(0));
        let records = rows
            .iter()
            .map(|r| Record {
                id: format!("cc:{}", r.int(0)),
                date: r.text(1).into(),
                who: r.text(2).into(),
                body: r.text(3).into(),
            })
            .collect();
        Ok(Some((hit.text(1).into(), records)))
    }
}

fn folders(root: &Path) -> Vec<PathBuf> {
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
fn logs(folder: &Path) -> Vec<PathBuf> {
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

/// Add one log file's records. Lines already stored (also from a resumed copy) are skipped.
fn read_file(
    db: &Db,
    insert: &mut Statement,
    project: &str,
    path: &Path,
    name: &str,
    mut log: impl BufRead,
) -> Result<(), String> {
    let sub = path.components().any(|c| c.as_os_str() == "subagents");
    let (mut title, mut folder) = (String::new(), String::new());
    let mut line = Vec::new();
    loop {
        line.clear();
        match log.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        // A line still being written is read on the next import.
        let Some(entry) = Json::parse(&String::from_utf8_lossy(&line)) else {
            continue;
        };
        // customTitle is read last, so it wins.
        for key in ["aiTitle", "customTitle"] {
            if !text(&entry, key).is_empty() {
                title = text(&entry, key).to_owned();
            }
        }
        if !text(&entry, "cwd").is_empty() {
            folder = text(&entry, "cwd").to_owned();
        }
        let uid = text(&entry, "uuid");
        if uid.is_empty() {
            continue;
        }
        let date = jv::head(text(&entry, "timestamp"), 16).replace('T', " ");
        for (n, who, body) in records(&entry) {
            let body = redact(&body);
            let who = if sub { format!("subagent {who}") } else { who.to_owned() };
            for (k, piece) in jv::pieces(body.trim(), CHUNK).enumerate() {
                let id = format!("{uid}.{n}.{k}");
                insert.query(&[
                    (&id).into(),
                    project.into(),
                    name.into(),
                    (&date).into(),
                    (&who).into(),
                    piece.into(),
                ])?;
            }
        }
    }
    db.query(
        "update msg set title=?, folder=? where file=?",
        &[(&redact(&title)).into(), (&folder).into(), name.into()],
    )?;
    Ok(())
}

fn block_text(content: Option<&Json>) -> String {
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
fn without_reminders(mut rest: &str) -> String {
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
fn records(entry: &Json) -> Vec<(usize, &str, String)> {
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
                if name.starts_with("mcp__history") {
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
