//! Chats from your computers, kept by the web app.
//!
//! `sarissio sync` runs on a computer: it tells the server which projects it has, and
//! sends the chats of the ones you switched on there, secrets removed, to the web app's
//! API with a sync key made in the app.
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::Duration;

use crate::claude::Store;
use crate::history::History;
use crate::jv::{self, list, text, truthy, Json};
use crate::sqlite::{Db, Value};

const BATCH: usize = 2 << 20;

const SCHEMA: &str = "
create table if not exists computer(name text primary key, seen integer, error text);
create table if not exists source(computer text, tool text, project text, chats integer, bytes integer,
    enabled integer not null default 0, primary key(computer, tool, project));
create table if not exists setting(name text primary key, value text);
";

const TOOLS: [&str; 2] = ["claude", "opencode"];
/// Seconds between syncs; 0 is only when asked.
const INTERVALS: [i64; 4] = [300, 900, 3600, 0];
/// How often the agent asks whether there is anything to do.
const CHECK: Duration = Duration::from_secs(15);

fn open(store: &Store) -> Result<Db, String> {
    let db = store.connect()?;
    db.batch(SCHEMA)?;
    Ok(db)
}

/// What a project is called in the chat index.
fn index_name(computer: &str, tool: &str, project: &str) -> String {
    format!("{computer}/{tool}/{project}")
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn number(v: &Json, key: &str) -> i64 {
    match v.get(key) {
        Some(Json::Number(n)) => n.parse().unwrap_or(0),
        _ => 0,
    }
}

fn setting(db: &Db, name: &str, otherwise: &str) -> Result<String, String> {
    let rows = db.query("select value from setting where name = ?", &[name.into()])?;
    Ok(rows.first().map_or(otherwise, |r| r.text(0)).to_owned())
}

fn keep(db: &Db, name: &str, value: &str) -> Result<(), String> {
    db.query(
        "insert into setting values(?1, ?2) on conflict(name) do update set value = ?2",
        &[name.into(), value.into()],
    )?;
    Ok(())
}

/// What every computer is told: how often, what to do with changed chats, and whether
/// it was asked to sync now (`run` goes up each time).
fn plan(db: &Db) -> Result<Vec<(&'static str, Json)>, String> {
    let mut paused = Vec::new();
    for tool in TOOLS {
        if setting(db, &format!("paused.{tool}"), "")? == "1" {
            paused.push(jv::s(tool));
        }
    }
    Ok(vec![
        (
            "interval",
            jv::n(setting(db, "interval", "300")?.parse::<i64>().unwrap_or(300)),
        ),
        ("conflict", jv::s(setting(db, "conflict", "update")?)),
        ("run", jv::n(setting(db, "run", "0")?.parse::<i64>().unwrap_or(0))),
        ("paused", Json::Array(paused)),
    ])
}

fn ask_for_sync(db: &Db) -> Result<(), String> {
    let next = setting(db, "run", "0")?.parse::<i64>().unwrap_or(0) + 1;
    keep(db, "run", &next.to_string())
}

/// Change how syncing is done, or ask for a sync now.
pub fn options(store: &Store, body: &Json) -> Result<Json, String> {
    let db = open(store)?;
    if body.get("interval").is_some() {
        let interval = number(body, "interval");
        if !INTERVALS.contains(&interval) {
            return Ok(jv::error("No such interval."));
        }
        keep(&db, "interval", &interval.to_string())?;
    }
    if ["skip", "update"].contains(&text(body, "conflict")) {
        keep(&db, "conflict", text(body, "conflict"))?;
    }
    if TOOLS.contains(&text(body, "tool")) {
        keep(
            &db,
            &format!("paused.{}", text(body, "tool")),
            if truthy(body.get("paused")) { "1" } else { "0" },
        )?;
    }
    if truthy(body.get("now")) {
        ask_for_sync(&db)?;
    }
    Ok(jv::obj([]))
}

/// Take one message from a computer. The answer says what to send next.
pub fn receive(store: &Store, message: &Json) -> Result<Json, String> {
    let computer = text(message, "computer");
    if computer.is_empty() || computer.contains('/') {
        return Err("the message has no computer name".into());
    }
    let db = open(store)?;
    db.batch("begin immediate")?;
    db.query(
        "insert into computer values(?1, ?2, ?3) on conflict(name) do update set seen = ?2, error = ?3",
        &[computer.into(), Value::Int(now()), text(message, "error").into()],
    )?;
    if message.get("sources").is_some() {
        // Projects the computer no longer has, and that are not switched on, are forgotten.
        db.query(
            "delete from source where computer = ? and enabled = 0",
            &[computer.into()],
        )?;
        for s in list(message, "sources") {
            db.query(
                "insert into source(computer, tool, project, chats, bytes) values(?1, ?2, ?3, ?4, ?5)
                 on conflict(computer, tool, project) do update set chats = ?4, bytes = ?5",
                &[
                    computer.into(),
                    text(s, "tool").into(),
                    text(s, "project").into(),
                    Value::Int(number(s, "chats")),
                    Value::Int(number(s, "bytes")),
                ],
            )?;
        }
    }
    let mut paused = Vec::new();
    for tool in TOOLS {
        if setting(&db, &format!("paused.{tool}"), "")? == "1" {
            paused.push(tool);
        }
    }
    let mut enabled: Vec<(String, String)> = db
        .query(
            "select tool, project from source where computer = ? and enabled = 1",
            &[computer.into()],
        )?
        .iter()
        .map(|r| (r.text(0).to_owned(), r.text(1).to_owned()))
        .collect();
    enabled.retain(|e| !paused.contains(&e.0.as_str()));
    for chat in list(message, "chats") {
        let (tool, project) = (text(chat, "tool"), text(chat, "project"));
        // Switched off since the computer asked: not stored.
        if !enabled.iter().any(|e| e.0 == tool && e.1 == project) {
            continue;
        }
        let key = format!("{tool}/{computer}/{}", text(chat, "key"));
        let name = index_name(computer, tool, project);
        db.query("delete from msg where file = ?", &[(&key).into()])?;
        for row in list(chat, "rows") {
            let uid = format!("{key}#{}", text(row, "uid"));
            db.query(
                "insert or ignore into msg(uid, project, file, title, folder, date, who, body) values(?,?,?,?,?,?,?,?)",
                &[
                    (&uid).into(),
                    (&name).into(),
                    (&key).into(),
                    text(chat, "title").into(),
                    text(chat, "folder").into(),
                    text(row, "date").into(),
                    text(row, "who").into(),
                    text(row, "body").into(),
                ],
            )?;
        }
        db.query(
            "insert or replace into file values(?,?,?)",
            &[(&key).into(), (&name).into(), text(chat, "stamp").into()],
        )?;
    }
    let mut stamps = Vec::new();
    let prefix = format!("{computer}/");
    for r in db.query("select path, stamp, project from file", &[])? {
        let Some((tool, rest)) = r.text(0).split_once('/') else {
            continue;
        };
        if let Some(key) = rest.strip_prefix(&prefix) {
            stamps.push((format!("{tool}/{key}"), jv::s(r.text(1))));
        }
    }
    let plan = plan(&db)?;
    db.batch("commit")?;
    let enabled = enabled
        .into_iter()
        .map(|(t, p)| jv::obj([("tool", jv::s(t)), ("project", jv::s(p))]))
        .collect();
    let mut answer = vec![
        ("enabled", Json::Array(enabled)),
        ("stamps", Json::Object(stamps.into_iter().collect())),
    ];
    answer.extend(plan);
    Ok(Json::Object(
        answer.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
    ))
}

/// What the Settings page shows.
pub fn overview(store: &Store) -> Result<Json, String> {
    let db = open(store)?;
    let computers = db.query("select name, seen, error from computer order by name", &[])?;
    let computers = computers
        .iter()
        .map(|r| {
            jv::obj([
                ("name", jv::s(r.text(0))),
                ("ago", jv::n((now() - r.int(1)).max(0))),
                ("error", jv::s(r.text(2))),
            ])
        })
        .collect();
    let kept: HashMap<String, i64> = db
        .query("select project, count(distinct file) from msg group by project", &[])?
        .iter()
        .map(|r| (r.text(0).to_owned(), r.int(1)))
        .collect();
    let projects = db.query(
        "select computer, tool, project, chats, bytes, enabled from source order by computer, tool, project",
        &[],
    )?;
    let projects = projects
        .iter()
        .map(|r| {
            let synced = kept
                .get(&index_name(r.text(0), r.text(1), r.text(2)))
                .copied()
                .unwrap_or(0);
            jv::obj([
                ("computer", jv::s(r.text(0))),
                ("tool", jv::s(r.text(1))),
                ("project", jv::s(r.text(2))),
                ("chats", jv::n(r.int(3))),
                ("bytes", jv::n(r.int(4))),
                ("enabled", Json::Bool(r.int(5) != 0)),
                ("synced", jv::n(synced)),
            ])
        })
        .collect();
    let mut answer = vec![
        ("computers", Json::Array(computers)),
        ("projects", Json::Array(projects)),
        ("user", jv::s(std::env::var("USER").unwrap_or_default())),
    ];
    answer.extend(plan(&db)?);
    Ok(Json::Object(
        answer.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
    ))
}

/// Switch a project on or off. Switching off also removes its chats from the server.
pub fn choose(store: &Store, body: &Json) -> Result<Json, String> {
    let (computer, tool, project) = (text(body, "computer"), text(body, "tool"), text(body, "project"));
    let enabled = truthy(body.get("enabled"));
    let db = open(store)?;
    db.batch("begin immediate")?;
    db.query(
        "update source set enabled = ? where computer = ? and tool = ? and project = ?",
        &[Value::Int(enabled.into()), computer.into(), tool.into(), project.into()],
    )?;
    if !enabled {
        let name = index_name(computer, tool, project);
        db.query("delete from msg where project = ?", &[(&name).into()])?;
        db.query("delete from file where project = ?", &[(&name).into()])?;
    }
    if enabled {
        ask_for_sync(&db)?;
    }
    db.batch("commit")?;
    if !enabled {
        db.batch("insert into msg_fts(msg_fts) values ('optimize')")?;
    }
    Ok(jv::obj([]))
}

/// A chat ready to send.
struct Outgoing {
    tool: &'static str,
    project: String,
    key: String,
    title: String,
    folder: String,
    stamp: String,
    rows: Vec<Json>,
}

impl Outgoing {
    fn json(self) -> Json {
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

struct Agent {
    /// host:port of the web app.
    server: String,
    key: String,
    computer: String,
    history: History,
}

impl Agent {
    fn send(&self, mut fields: Vec<(&str, Json)>) -> Result<Json, String> {
        fields.push(("computer", jv::s(self.computer.clone())));
        let message = Json::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
        let answer = post(&self.server, &self.key, &jv::out(&message))?;
        let answer = Json::parse(&answer).ok_or("the server's answer was not understood")?;
        match text(&answer, "error") {
            "" => Ok(answer),
            error => Err(error.into()),
        }
    }

    /// One round; returns how many chats were sent.
    fn round(&self) -> Result<usize, String> {
        let open = opencode(&self.history)?;
        let source = |tool: &str, project: &str, chats: i64, bytes: i64| {
            jv::obj([
                ("tool", jv::s(tool)),
                ("project", jv::s(project)),
                ("chats", jv::n(chats)),
                ("bytes", jv::n(bytes)),
            ])
        };
        let mut sources: Vec<Json> = self
            .history
            .claude
            .projects()?
            .iter()
            .filter(|p| number(p, "bytes") > 0)
            .map(|p| source("claude", text(p, "name"), number(p, "chats"), number(p, "bytes")))
            .collect();
        for (folder, chats) in &open {
            let bytes: usize = chats.iter().flat_map(|c| &c.rows).map(|r| text(r, "body").len()).sum();
            sources.push(source("opencode", folder, chats.len() as i64, bytes as i64));
        }
        let answer = self.send(vec![("sources", Json::Array(sources))])?;
        let enabled = |tool: &str| -> Vec<String> {
            list(&answer, "enabled")
                .iter()
                .filter(|e| text(e, "tool") == tool)
                .map(|e| text(e, "project").to_owned())
                .collect()
        };
        let stamps = answer.get("stamps").cloned().unwrap_or(Json::Null);
        let skip = text(&answer, "conflict") == "skip";
        let mut chats = claude(&self.history.claude, &enabled("claude"), &stamps, skip)?;
        let wanted = enabled("opencode");
        chats.extend(
            open.into_iter()
                .filter(|(folder, _)| wanted.contains(folder))
                .flat_map(|(_, chats)| chats)
                .filter(|c| {
                    let held = text(&stamps, &format!("opencode/{}", c.key));
                    held != c.stamp && !(skip && !held.is_empty())
                }),
        );
        let total = chats.len();
        let (mut batch, mut size) = (Vec::new(), 0);
        for chat in chats {
            let chat = chat.json();
            size += jv::out(&chat).len();
            batch.push(chat);
            if size >= BATCH {
                self.send(vec![("chats", Json::Array(std::mem::take(&mut batch)))])?;
                size = 0;
            }
        }
        if !batch.is_empty() {
            self.send(vec![("chats", Json::Array(batch))])?;
        }
        Ok(total)
    }
}

fn computer_name() -> String {
    let said = |program: &str, args: &[&str]| {
        let out = std::process::Command::new(program).args(args).output().ok()?;
        let name = String::from_utf8_lossy(&out.stdout).trim().replace('/', "-");
        (!name.is_empty()).then_some(name)
    };
    said("scutil", &["--get", "ComputerName"])
        .or_else(|| said("hostname", &[]))
        .unwrap_or_else(|| "computer".into())
}

/// One call to the web app. Plain HTTP, as the app itself is.
fn post(server: &str, key: &str, body: &str) -> Result<String, String> {
    let cannot = |e: std::io::Error| format!("Cannot reach {server}: {e}");
    let mut stream = TcpStream::connect(server).map_err(cannot)?;
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .map_err(cannot)?;
    stream
        .set_write_timeout(Some(Duration::from_secs(120)))
        .map_err(cannot)?;
    write!(
        stream,
        "POST /api/agent HTTP/1.1\r\nHost: {server}\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .map_err(cannot)?;
    let mut reply = Vec::new();
    stream.take(64 << 20).read_to_end(&mut reply).map_err(cannot)?;
    let reply = String::from_utf8_lossy(&reply);
    let (head, body) = reply.split_once("\r\n\r\n").ok_or(format!("{server} did not answer"))?;
    match head.split_whitespace().nth(1) {
        Some("200") => Ok(body.to_owned()),
        Some("401") => Err("The sync key is not right. Make a new one in the app, then run with --new-key.".into()),
        _ => Err(format!("{server} said: {}", head.lines().next().unwrap_or(""))),
    }
}

/// The key from SARISSIO_KEY, the file it was saved to, or asked for once.
fn sync_key(folder: &std::path::Path, fresh: bool) -> Result<String, String> {
    if let Ok(key) = std::env::var("SARISSIO_KEY") {
        return Ok(key.trim().to_owned());
    }
    let file = folder.join("sync-key");
    if !fresh {
        if let Ok(key) = std::fs::read_to_string(&file) {
            return Ok(key.trim().to_owned());
        }
    }
    eprint!("Paste the sync key from the app and press Enter (it stays hidden): ");
    let mut key = String::new();
    // Not shown while typed, so that it is not left on screen. Without a terminal `stty` does nothing.
    let echo = |how: &str| {
        std::process::Command::new("stty")
            .arg(how)
            .stderr(std::process::Stdio::null())
            .status()
    };
    let _ = echo("-echo");
    let read = std::io::stdin().read_line(&mut key);
    let _ = echo("echo");
    eprintln!();
    read.map_err(|e| e.to_string())?;
    let key = key.trim().to_owned();
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("That is not a sync key.".into());
    }
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&file);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)
        .and_then(|mut f| writeln!(f, "{key}"))
        .map_err(|e| e.to_string())?;
    Ok(key)
}

/// `sarissio sync --server http://host:port [--new-key] [--once]`; how often is set in the app.
pub fn run(args: &[String]) -> Result<(), String> {
    let (mut server, mut fresh, mut once) = (String::new(), false, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--server" => server = args.next().cloned().ok_or("--server needs a value")?,
            "--new-key" => fresh = true,
            "--once" => once = true,
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    let server = server
        .strip_prefix("http://")
        .unwrap_or(&server)
        .trim_end_matches('/')
        .to_owned();
    if server.is_empty() || server.contains(['/', ' ']) {
        return Err("--server http://address:port is required".into());
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let mut history = History::from_env();
    // Its own copy to send from, apart from the index the search tool uses.
    history.claude.db = PathBuf::from(&home).join(".local/share/sarissio/outbox.db");
    let key = sync_key(&std::path::Path::new(&home).join(".local/share/sarissio"), fresh)?;
    let agent = Agent {
        server,
        key,
        computer: computer_name(),
        history,
    };
    // The last full sync: when, and at which "sync now".
    let mut done: Option<(std::time::Instant, i64)> = None;
    loop {
        let outcome = agent.send(Vec::new()).and_then(|plan| {
            let (interval, run) = (number(&plan, "interval"), number(&plan, "run"));
            let due =
                done.is_none_or(|(at, ran)| ran != run || (interval > 0 && at.elapsed().as_secs() >= interval as u64));
            if !due {
                return Ok(None);
            }
            let sent = agent.round()?;
            done = Some((std::time::Instant::now(), run));
            Ok(Some(sent))
        });
        match outcome {
            Ok(Some(sent)) if sent > 0 || once => println!("sent {sent} chat(s)"),
            Ok(_) => {}
            Err(e) => {
                if !once {
                    eprintln!("sync: {e}");
                }
                let _ = agent.send(vec![("error", jv::s(e.clone()))]);
                if once {
                    return Err(e);
                }
            }
        }
        if once {
            return Ok(());
        }
        std::thread::sleep(CHECK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_switched_on_projects_are_kept_and_off_removes_them() {
        let folder = std::env::temp_dir().join(format!("sync-{}", std::process::id()));
        let store = Store {
            projects: folder.join("none"),
            db: folder.join("history.db"),
        };
        let say = |text: &str| receive(&store, &Json::parse(text).unwrap()).unwrap();
        let chat = r#"{"computer":"mac","chats":[{"tool":"opencode","project":"/w","key":"s1","title":"Fix","folder":"/w","stamp":"1:a","rows":[{"uid":"m.0","date":"2026-12-22 10:00","who":"user","body":"tokenizer bug"}]}]}"#;
        say(r#"{"computer":"mac","sources":[{"tool":"opencode","project":"/w","chats":1,"bytes":13}]}"#);
        say(chat);
        assert!(store.chats().unwrap().is_empty(), "not switched on yet");
        let pick = |on: bool| {
            Json::parse(&format!(
                r#"{{"computer":"mac","tool":"opencode","project":"/w","enabled":{on}}}"#
            ))
            .unwrap()
        };
        choose(&store, &pick(true)).unwrap();
        say(chat);
        let answer = say(chat); // sending again changes nothing
        assert_eq!(
            answer
                .get("stamps")
                .and_then(|s| s.get("opencode/s1"))
                .and_then(Json::as_str),
            Some("1:a")
        );
        let chats = store.chats().unwrap();
        assert_eq!((chats.len(), chats[0].source, chats[0].records), (1, "opencode", 1));
        assert_eq!(store.search("\"tokenizer\"", "", 5).unwrap().len(), 1);
        choose(&store, &pick(false)).unwrap();
        assert!(store.chats().unwrap().is_empty() && store.search("\"tokenizer\"", "", 5).unwrap().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
