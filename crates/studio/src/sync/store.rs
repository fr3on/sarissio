//! The server's side: what each computer has, what is switched on, and the chats kept.

use std::collections::HashMap;

use super::full;
use crate::claude::Store;
use crate::jv::{self, list, text, truthy, Json};
use crate::redact::redact;
use crate::sqlite::{Db, Value};

pub(crate) const SCHEMA: &str = "
create table if not exists computer(name text primary key, seen integer, error text);
create table if not exists source(computer text, tool text, project text, chats integer, bytes integer,
    enabled integer not null default 0, primary key(computer, tool, project));
create table if not exists setting(name text primary key, value text);
";

pub(crate) const TOOLS: [&str; 2] = ["claude", "opencode"];
/// Seconds between syncs; 0 is only when asked.
const INTERVALS: [i64; 4] = [300, 900, 3600, 0];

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

pub(crate) fn number(v: &Json, key: &str) -> i64 {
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
        // Removed here too: a computer may still run an older program that misses some.
        let title = redact(text(chat, "title"));
        let folder = text(chat, "folder");
        for row in list(chat, "rows") {
            let uid = format!("{key}#{}", text(row, "uid"));
            db.query(
                "insert or ignore into msg(uid, project, file, title, folder, date, who, body) values(?,?,?,?,?,?,?,?)",
                &[
                    (&uid).into(),
                    (&name).into(),
                    (&key).into(),
                    (&title).into(),
                    folder.into(),
                    text(row, "date").into(),
                    text(row, "who").into(),
                    (&redact(text(row, "body"))).into(),
                ],
            )?;
        }
        db.query(
            "insert or replace into file values(?,?,?)",
            &[(&key).into(), (&name).into(), text(chat, "stamp").into()],
        )?;
    }
    if let Some(file @ Json::Object(_)) = message.get("file") {
        // Switched off since the computer asked: not stored.
        if enabled.iter().any(|e| e.0 == "claude" && e.1 == text(file, "project")) {
            full::receive(store, computer, file)?;
        }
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
        ("files", full::stamps(store, computer)),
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
        if tool == "claude" {
            full::forget(store, computer, project)?;
        }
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
