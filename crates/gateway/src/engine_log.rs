//! What the model server says about each request in the journal: real token counts,
//! speed and why it stopped. Copied into the history, next to what the gateway saw.
use std::collections::HashMap;
use std::process::Command;

use sarissio_common::sqlite::{Db, Value};

/// A finished request.
#[derive(Debug, PartialEq)]
pub struct Done {
    pub at: u64,
    pub id: String,
    pub path: &'static str,
    pub messages: Option<i64>,
    pub tools: Option<i64>,
    pub context: i64,
    pub cached: i64,
    pub output: i64,
    pub reasoning: i64,
    pub first: String,
    pub speed: String,
    pub total: String,
    pub finish: String,
}

/// The value after `name=` among the words of a line.
fn field<'a>(words: &[&'a str], name: &str) -> Option<&'a str> {
    words.iter().find_map(|w| w.strip_prefix(name)?.strip_prefix('='))
}

fn path(id: &str) -> &'static str {
    if id.starts_with("msg_") {
        "/v1/messages"
    } else if id.starts_with("resp_") {
        "/v1/responses"
    } else if id.starts_with("cmpl-") {
        "/v1/completions"
    } else {
        "/v1/chat/completions"
    }
}

/// Read lines as `journalctl -o short-unix` prints them. `asked` carries what was seen
/// when a request began until its end appears.
pub fn parse(text: &str, asked: &mut HashMap<String, (i64, i64)>) -> Vec<Done> {
    let mut done = Vec::new();
    for line in text.lines() {
        let Some((head, message)) = line.split_once("]: I req ") else {
            continue;
        };
        let words: Vec<&str> = message.split_whitespace().collect();
        let (Some(&id), Some(&second)) = (words.first(), words.get(1)) else {
            continue;
        };
        let number = |name| field(&words, name).and_then(|v| v.parse::<i64>().ok());
        if second != "done" {
            if let (Some(messages), Some(tools)) = (number("msgs"), number("tools")) {
                // Some requests never report an end; do not keep them for ever.
                if asked.len() >= 4096 {
                    asked.clear();
                }
                asked.insert(id.to_owned(), (messages, tools));
            }
            continue;
        }
        let at = head.split(['.', ' ']).next().and_then(|t| t.parse().ok());
        // "... ttft=0.02s 131.3 tok/s 0.14s"
        let speed = words
            .iter()
            .position(|&w| w == "tok/s")
            .and_then(|i| i.checked_sub(1))
            .map_or("", |i| words[i]);
        let cached = words
            .iter()
            .position(|&w| w == "(cache")
            .and_then(|i| words.get(i + 1)?.trim_end_matches(')').parse().ok());
        let (Some(at), Some(context)) = (at, number("prompt")) else {
            continue;
        };
        let begun = asked.remove(id);
        done.push(Done {
            at,
            id: id.to_owned(),
            path: path(id),
            messages: begun.map(|b| b.0),
            tools: begun.map(|b| b.1),
            context,
            cached: cached.unwrap_or(0),
            output: number("gen").unwrap_or(0),
            reasoning: number("reason").unwrap_or(0),
            first: field(&words, "ttft").map_or(String::new(), |v| v.trim_end_matches('s').into()),
            speed: speed.into(),
            total: words.last().map_or("", |v| v.trim_end_matches('s')).into(),
            finish: field(&words, "finish").unwrap_or("").into(),
        });
    }
    done
}

/// Put them in the history. A request the gateway already noted (same API, same moment) is
/// filled in; any other gets its own row. Seeing a line twice changes nothing.
pub fn store(db: &Db, done: &[Done]) -> Result<(), String> {
    db.batch("BEGIN IMMEDIATE")?;
    for d in done {
        let id = Value::Text(&d.id);
        if !db
            .query("SELECT 1 FROM requests WHERE engine_id = ?1", &[id])?
            .is_empty()
        {
            continue;
        }
        let near = db.query(
            "SELECT rowid FROM requests WHERE engine_id IS NULL AND path = ?1 AND abs(at - ?2) <= 2
             ORDER BY abs(at - ?2), rowid LIMIT 1",
            &[Value::Text(d.path), Value::Int(d.at as i64)],
        )?;
        let row = match near.first() {
            Some(r) => r.int(0),
            None => {
                let ok = matches!(d.finish.as_str(), "stop" | "length" | "tool_calls" | "end_turn");
                db.query(
                    "INSERT INTO requests(at, path, ok) VALUES(?1, ?2, ?3)",
                    &[Value::Int(d.at as i64), Value::Text(d.path), Value::Int(ok.into())],
                )?;
                db.query("SELECT last_insert_rowid()", &[])?[0].int(0)
            }
        };
        let count = |v: Option<i64>| v.map_or(String::new(), |v| v.to_string());
        let (messages, tools) = (count(d.messages), count(d.tools));
        db.query(
            "UPDATE requests SET engine_id = ?1, messages = coalesce(NULLIF(?2,''), messages), tools = NULLIF(?3,''),
               context = ?4, cached = ?5, output = ?6, reasoning = ?7, first = NULLIF(NULLIF(?8,''),'-'),
               speed = NULLIF(NULLIF(?9,''),'-'), total = NULLIF(NULLIF(?10,''),'-'), finish = ?11
             WHERE rowid = ?12",
            &[
                Value::Text(&d.id),
                Value::Text(&messages),
                Value::Text(&tools),
                Value::Int(d.context),
                Value::Int(d.cached),
                Value::Int(d.output),
                Value::Int(d.reasoning),
                Value::Text(&d.first),
                Value::Text(&d.speed),
                Value::Text(&d.total),
                Value::Text(&d.finish),
                Value::Int(row),
            ],
        )?;
    }
    db.batch("COMMIT")
}

/// The engine's journal lines from `since` (seconds since 1970) on.
pub fn journal(since: u64) -> String {
    let since = format!("@{since}");
    let run = Command::new("journalctl")
        .args([
            "--user",
            "-u",
            "sarissio-engine",
            "-o",
            "short-unix",
            "--no-pager",
            "--since",
            &since,
        ])
        .output();
    run.map_or(String::new(), |out| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_comes_from_the_id() {
        assert_eq!(path("resp_1"), "/v1/responses");
        assert_eq!(path("chatcmpl-1"), "/v1/chat/completions");
    }

    const LINES: &str = "\
1797944026.39 h radiance[1]: I req chatcmpl-a chat stream from 127.0.0.1:1 model=qwen4 msgs=3 tools=14 prompt=7131 tok n=1 max_tokens=9
1797944027.90 h radiance[1]: I req chatcmpl-a done from 127.0.0.1:1 finish=stop prompt=7131 (cache 6000) gen=40 reason=12 ttft=0.20s 31.5 tok/s 1.47s
1797944028.00 h radiance[1]: I something else";

    #[test]
    fn a_request_is_read_and_stored_once() {
        let done = parse(LINES, &mut HashMap::new());
        assert_eq!(done.len(), 1);
        let d = &done[0];
        assert_eq!(
            (d.at, d.messages, d.tools, d.context, d.cached),
            (1797944027, Some(3), Some(14), 7131, 6000)
        );
        assert_eq!(
            (d.output, d.first.as_str(), d.speed.as_str(), d.total.as_str()),
            (40, "0.20", "31.5", "1.47")
        );

        let folder = std::env::temp_dir().join(format!("engine-log-{}", std::process::id()));
        let db = sarissio_common::history::open(&folder).unwrap();
        // What the gateway noted for the same request is filled in, not doubled.
        db.batch("INSERT INTO requests(at, path, ok, thoughts) VALUES(1797944028, '/v1/chat/completions', 1, 2)")
            .unwrap();
        store(&db, &done).unwrap();
        store(&db, &done).unwrap();
        let rows = db
            .query("SELECT count(*), max(thoughts), max(output) FROM requests", &[])
            .unwrap();
        assert_eq!((rows[0].int(0), rows[0].int(1), rows[0].int(2)), (1, 2, 40));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
