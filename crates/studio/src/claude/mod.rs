//! Imported Claude Code chats: a private on-disk index, updated file by file.
//!
//! Kept: what you wrote, the answers, commands, edited paths with the start of each edit,
//! questions and the end of errors. Left out: thinking, images, files the agent read and
//! injected messages. Text is redacted before it is stored.
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::jv::{self, text, Json};
use crate::redact::redact;
use parse::{folders, logs, records};

mod parse;
use crate::sqlite::{Db, Statement};
pub use parse::mark;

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
    /// Which chat it is from, subagents counted with their chat.
    pub chat: String,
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
                .truncate(false)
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

    /// Best first. `match_` is an FTS5 query; `days` are the first and last day wanted.
    pub fn search(&self, match_: &str, folder: &str, days: (&str, &str), limit: i64) -> Result<Vec<Hit>, String> {
        self.ranked(match_, folder, days, limit, false)
    }

    /// As `search`, leaving out tool calls and their output when `said_only`.
    pub(crate) fn ranked(
        &self,
        match_: &str,
        folder: &str,
        days: (&str, &str),
        limit: i64,
        said_only: bool,
    ) -> Result<Vec<Hit>, String> {
        if !self.db.exists() {
            return Ok(Vec::new());
        }
        let like = format!("%{folder}%");
        let rows = self.connect()?.query(
            "select m.id, m.title, m.folder, m.date, m.who, snippet(msg_fts, 0, '', '', ' ... ', 60), m.file \
             from msg_fts join msg m on m.id = msg_fts.rowid \
             where msg_fts match ? and coalesce(m.folder, '') like ? \
             and substr(coalesce(m.date, ''), 1, 10) between ? and ? \
             and (? = 0 or m.who not in ('tool', 'error', 'subagent tool', 'subagent error')) \
             order by bm25(msg_fts) limit ?",
            &[
                match_.into(),
                (&like).into(),
                days.0.into(),
                days.1.into(),
                i64::from(said_only).into(),
                limit.into(),
            ],
        )?;
        Ok(rows
            .iter()
            .map(|r| Hit {
                id: format!("cc:{}", r.int(0)),
                chat: r
                    .text(6)
                    .split("/subagents/")
                    .next()
                    .unwrap_or("")
                    .trim_end_matches(".jsonl")
                    .into(),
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

    /// The records with these numbers, each cut to its start.
    pub fn starts(&self, numbers: &[i64]) -> Result<Vec<Record>, String> {
        if numbers.is_empty() || !self.db.exists() {
            return Ok(Vec::new());
        }
        let marks = vec!["?"; numbers.len()].join(",");
        let values: Vec<_> = numbers.iter().map(|n| (*n).into()).collect();
        let sql = format!("select id, date, who, substr(body, 1, 300) from msg where id in ({marks})");
        Ok(self
            .connect()?
            .query(&sql, &values)?
            .iter()
            .map(|r| Record {
                id: format!("cc:{}", r.int(0)),
                date: r.text(1).into(),
                who: r.text(2).into(),
                body: r.text(3).into(),
            })
            .collect())
    }

    /// One exchange: the record and what follows it in its file, up to the next prompt.
    pub fn turn(&self, number: i64) -> Result<Option<(String, Vec<Record>)>, String> {
        if !self.db.exists() {
            return Ok(None);
        }
        let db = self.connect()?;
        let hit = db.query("select file, title from msg where id=?", &[number.into()])?;
        let Some(hit) = hit.first() else { return Ok(None) };
        let rows = db.query(
            "select id, date, who, body, uid from msg where file=?1 and id>=?2 and id < coalesce(\
             (select min(id) from msg where file=?1 and who like '%user' and id > \
             (select min(id) from msg where file=?1 and id>?2 and who not like '%user')), 9223372036854775807) order by id",
            &[hit.text(0).into(), number.into()],
        )?;
        // A long record is stored in pieces, `uuid.n.0`, `uuid.n.1`…: put each one back together.
        let mut records: Vec<Record> = Vec::new();
        let mut before = "";
        for r in &rows {
            let stem = r.text(4).rsplit_once('.').map_or(r.text(4), |(stem, _)| stem);
            match records.last_mut() {
                Some(last) if stem == before => last.body.push_str(r.text(3)),
                _ => records.push(Record {
                    id: format!("cc:{}", r.int(0)),
                    date: r.text(1).into(),
                    who: r.text(2).into(),
                    body: r.text(3).into(),
                }),
            }
            before = stem;
        }
        Ok(Some((hit.text(1).into(), crate::history::shorten(records))))
    }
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
