//! What happened, kept in a SQLite database: requests, samples of the card and the model
//! server, and events. Counts and timings only: no message text. Nothing is deleted.
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::json::Json;
use crate::sqlite::{Db, Value};

/// Columns added to `requests` after its first version.
pub const ADDED_COLUMNS: [&str; 9] = [
    "engine_id TEXT",
    "tools INTEGER",
    "cached INTEGER",
    "output INTEGER",
    "reasoning INTEGER",
    "speed REAL",
    "finish TEXT",
    "agent TEXT", // the program that asked, by its User-Agent
    "who TEXT",   // the name of the key it came with, if it is a person's or a device's
];

const FILE: &str = "history.db";

const SCHEMA: &str = "
PRAGMA journal_mode=WAL;
PRAGMA synchronous=NORMAL;
CREATE TABLE IF NOT EXISTS requests(at INTEGER NOT NULL, path TEXT, ok INTEGER, first REAL, total REAL,
  messages INTEGER, context INTEGER, thoughts INTEGER, repeats INTEGER);
CREATE TABLE IF NOT EXISTS samples(at INTEGER NOT NULL, busy REAL, temp REAL, watts REAL, up INTEGER,
  running INTEGER, speed REAL, \"read\" REAL, used INTEGER, pool INTEGER);
CREATE TABLE IF NOT EXISTS events(at INTEGER NOT NULL, what TEXT, outcome TEXT);
CREATE INDEX IF NOT EXISTS requests_at ON requests(at);
CREATE INDEX IF NOT EXISTS samples_at ON samples(at);
CREATE INDEX IF NOT EXISTS events_at ON events(at);
";

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The database in `folder`, made on first use and private to its owner.
pub fn open(folder: &Path) -> Result<Db, String> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
        .map_err(|e| e.to_string())?;
    let path = folder.join(FILE);
    let new = !path.exists();
    let db = Db::open(&path)?;
    db.wait(3000); // the gateway and the app's helper share it
    if new {
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    db.batch(SCHEMA)?;
    for column in ADDED_COLUMNS {
        // Fails when the column is already there, which is fine.
        let _ = db.batch(&format!("ALTER TABLE requests ADD COLUMN {column}"));
    }
    db.batch("CREATE INDEX IF NOT EXISTS requests_engine ON requests(engine_id)")?;
    Ok(db)
}

/// Add one row to a table. A failure is reported and otherwise ignored: serving goes on.
/// Table and column names come from this program, never from a request.
pub fn add(folder: &Path, table: &str, fields: Vec<(&str, Json)>) {
    let mut columns = String::from("at");
    let mut marks = String::from("?");
    let mut texts = Vec::new();
    for (name, value) in fields {
        columns += &format!(",\"{name}\"");
        marks += ",NULLIF(?,'')"; // empty text stands for no value
        texts.push(match value {
            Json::Number(n) => n,
            Json::String(s) => s,
            Json::Bool(b) => u8::from(b).to_string(),
            _ => String::new(),
        });
    }
    let mut values = vec![Value::Int(now() as i64)];
    values.extend(texts.iter().map(Value::from));
    let sql = format!("INSERT INTO {table}({columns}) VALUES({marks})");
    if let Err(e) = open(folder).and_then(|db| db.query(&sql, &values).map(drop)) {
        eprintln!("history: {e}");
    }
}

/// The answer to a query whose one column is a JSON object per row.
pub fn rows(db: &Db, sql: &str, values: &[Value]) -> Result<Vec<Json>, String> {
    let rows = db.query(sql, values)?;
    Ok(rows.iter().filter_map(|r| Json::parse(r.text(0))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_added_is_read_back() {
        let folder = std::env::temp_dir().join(format!("history-{}", std::process::id()));
        add(&folder, "events", vec![("what", Json::String("it's\n\"x\"".into()))]);
        add(
            &folder,
            "requests",
            vec![("ok", Json::Bool(true)), ("first", Json::Null)],
        );
        let db = open(&folder).unwrap();
        let events = rows(
            &db,
            "SELECT json_object('what', what, 'outcome', outcome) FROM events",
            &[],
        )
        .unwrap();
        assert_eq!(events[0].get("what").and_then(Json::as_str), Some("it's\n\"x\""));
        assert_eq!(events[0].get("outcome"), Some(&Json::Null));
        let kept = db.query("SELECT typeof(ok), typeof(first) FROM requests", &[]).unwrap();
        assert_eq!((kept[0].text(0), kept[0].text(1)), ("integer", "null"));
        fs::remove_dir_all(folder).unwrap();
    }
}
