//! Import from a made-up Claude Code log and search a made-up opencode database.
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::{env, fs};

use sarissio::claude::Store;
use sarissio::history::History;
use sarissio::jv::{self, Json};
use sarissio::sqlite::Db;

const OPENCODE: &str = "create table session_v2(id, title, directory, time_created);
create table session_message(id, session_id, type, seq, data, time_created);
create table session_part(message_id, ordinal, data);";

fn folder(name: &str) -> PathBuf {
    let path = env::temp_dir().join(format!("sarissio-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn line(uid: &str, kind: &str, content: Json, extra: Option<(&str, Json)>) -> String {
    let mut entry = jv::obj([
        ("type", jv::s(kind)),
        ("uuid", jv::s(uid)),
        ("cwd", jv::s("/p/cube")),
        ("timestamp", jv::s("2026-01-02T03:04:05Z")),
        ("message", jv::obj([("content", content)])),
    ]);
    if let Some((key, value)) = extra {
        entry.set(key, value);
    }
    jv::out(&entry)
}

fn blocks(json: &str) -> Json {
    Json::parse(json).unwrap()
}

#[test]
fn import_search_read_and_delete() {
    let tmp = folder("claude");
    let project = tmp.join("projects/-p-cube");
    fs::create_dir_all(project.join("s1/subagents")).unwrap();
    let key = format!("ghp_{}", "Z9y8".repeat(8)); // made up
    let chat = [
        r#"{"type":"custom-title","customTitle":"Footer"}"#.to_owned(),
        line(
            "1",
            "user",
            jv::s(format!("fix the footer links, token is {key}")),
            None,
        ),
        line(
            "2",
            "assistant",
            blocks(
                r#"[{"type":"thinking","thinking":"hiddenthought"},
            {"type":"text","text":"They now say soon. قررنا"},{"type":"tool_use","name":"Bash","input":{"command":"npm run build"}}]"#,
            ),
            None,
        ),
        line(
            "3",
            "user",
            blocks(r#"[{"type":"tool_result","is_error":true,"content":"Module not found"}]"#),
            None,
        ),
        line(
            "4",
            "user",
            blocks(r#"[{"type":"tool_result","content":"filecontents"}]"#),
            None,
        ),
        line(
            "5",
            "user",
            jv::s("<task-notification>injectedword</task-notification>"),
            None,
        ),
        line(
            "6",
            "user",
            jv::s("summaryword"),
            Some(("isCompactSummary", Json::Bool(true))),
        ),
        line(
            "7",
            "user",
            jv::s("real question <system-reminder>reminderword</system-reminder>"),
            None,
        ),
        r#"{"type": "user", "uuid": "8", "mess"#.to_owned(), // half written
    ];
    fs::write(project.join("s1.jsonl"), chat.join("\n")).unwrap();
    fs::write(project.join("s2.jsonl"), format!("{}\n", chat[1])).unwrap(); // a resumed copy
    fs::write(
        project.join("s1/subagents/a.jsonl"),
        line("9", "assistant", jv::s("agentword found"), None),
    )
    .unwrap();

    let store = Store {
        projects: tmp.join("projects"),
        db: tmp.join("h/history.db"),
    };
    let names = ["-p-cube", "../..", "nope"].map(String::from);
    assert_eq!(store.import(&names, |_, _| {}).unwrap(), 6);
    assert_eq!(store.import(&names[..1], |_, _| {}).unwrap(), 0, "nothing twice");
    assert_eq!(fs::metadata(&store.db).unwrap().permissions().mode() & 0o777, 0o600);
    let stored = |word: &str| {
        fs::read(&store.db)
            .unwrap()
            .windows(word.len())
            .any(|w| w == word.as_bytes())
    };
    assert!(!stored(&key), "key never stored");

    let hits = |word: &str| store.search(&format!("\"{word}\""), "", ("", "9999"), 10).unwrap();
    assert_eq!(hits("footer")[0].title, "Footer");
    assert_eq!(hits("قررنا").len(), 1);
    assert!(!hits("build").is_empty() && !hits("Module").is_empty());
    for hidden in [
        "hiddenthought",
        "filecontents",
        "injectedword",
        "summaryword",
        "reminderword",
    ] {
        assert!(hits(hidden).is_empty(), "{hidden}");
    }
    assert!(!hits("question").is_empty(), "reminder cut, message kept");
    assert_eq!(hits("agentword")[0].who, "subagent assistant");
    let number = hits("soon")[0].id[3..].parse().unwrap();
    assert_eq!(store.around(number, 2).unwrap().unwrap().0, "Footer");

    // A weak opencode match ranks below the full one from the import.
    let opencode = tmp.join("opencode.db");
    Db::open(&opencode)
        .unwrap()
        .batch(&format!(
            "{OPENCODE}
        insert into session_v2 values ('s','Other','/p/x',1000);
        insert into session_message values ('w','s','user',1,'{{\"text\": \"footer only here\"}}',1000);
        insert into session_message values ('z','s','user',2,'{{\"text\": \"now\"}}',9000);"
        ))
        .unwrap();
    let history = History {
        opencode,
        claude: store.clone(),
    };
    let order: Vec<String> = history
        .find("footer links", "", ("", ""), 5)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|h| h.title)
        .collect();
    assert_eq!(order[0], "Footer");
    assert!(order.iter().position(|t| t == "Other").unwrap() > 0);
    assert!(history.search("footer links", "", ("", ""), 5).unwrap().contains("cc:"));
    assert!(history.read(&hits("soon")[0].id).unwrap().contains("soon"));
    assert_eq!(history.read("cc:999999").unwrap(), "No record with that id.");

    store.delete("-p-cube").unwrap();
    assert!(hits("footer").is_empty() && !stored("Module not found"), "deleted");
    assert_eq!(store.import(&names[..1], |_, _| {}).unwrap(), 6, "can import again");
    fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn an_import_keeps_only_the_start_of_an_edit() {
    let tmp = folder("edits");
    let project = tmp.join("projects/-p-edit");
    fs::create_dir_all(&project).unwrap();
    let secret = "q7Zk".repeat(4); // made up
    let new = format!(
        "headword Authorization: Basic {secret} {} tailword",
        "filler ".repeat(100)
    );
    let edit = format!(
        r#"[{{"type":"tool_use","name":"Edit","input":{{"file_path":"/p/a.rs","new_string":"{new}"}}}},
        {{"type":"thinking","thinking":"x"}},{{"type":"image","source":{{"data":"picturebytes"}}}}]"#
    )
    .replace('\n', "");
    fs::write(project.join("s.jsonl"), line("1", "assistant", blocks(&edit), None)).unwrap();
    let store = Store {
        projects: tmp.join("projects"),
        db: tmp.join("history.db"),
    };
    store.import(&["-p-edit".to_owned()], |_, _| {}).unwrap();
    let kept = fs::read(&store.db).unwrap();
    let stored = |word: &str| kept.windows(word.len()).any(|w| w == word.as_bytes());
    assert!(stored("headword") && stored("/p/a.rs"));
    assert!(!stored("tailword"), "cut at 500 characters");
    assert!(!stored(&secret) && !stored("picturebytes"));
    fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn the_search_tool_over_stdio() {
    let tmp = folder("mcp");
    let path = tmp.join("t.db");
    let db = Db::open(&path).unwrap();
    db.batch(OPENCODE).unwrap();
    let add = |sql: &str, values: &[&str]| {
        let values: Vec<_> = values.iter().map(|v| (*v).into()).collect();
        db.query(sql, &values).unwrap();
    };
    let message = |text: &str| jv::out(&jv::obj([("text", jv::s(text))]));
    let key = format!("hf_{}", "a1B2".repeat(8)); // made up
    add("insert into session_v2 values ('s','Footer work','/p/cube',1000)", &[]);
    add(
        "insert into session_message values ('u','s','user',1,?,1000)",
        &[&message(&format!("set HF_TOKEN={key} and fix the footer links"))],
    );
    add(
        "insert into session_message values ('a','s','assistant',2,'{}',2000)",
        &[],
    );
    let pem = format!(
        "-----BEGIN RSA PRIVATE KEY-----\\n{}-----END RSA PRIVATE KEY-----",
        "MIIFAKEKEYMATERIAL\\n".repeat(60)
    ); // made up
    let parts = [
        r##"{"type":"text","text":"Decided: community links show soon instead of href=\"#\". قررنا نخلي الروابط قريبا"}"##.to_owned(),
        r#"{"type":"reasoning","text":"secretthought"}"#.to_owned(),
        r#"{"type":"tool","name":"history_search","state":{"input":{"query":"selfcall"}}}"#.to_owned(),
        r#"{"type":"tool","name":"shell","state":{"status":"completed","input":{"command":"npm run build"},"metadata":{"exit":1},"content":[{"type":"text","text":"Module not found"}]}}"#.to_owned(),
        format!(r#"{{"type":"tool","name":"shell","state":{{"status":"completed","input":{{"command":"cat deploy.pem"}},"metadata":{{"exit":1}},"content":[{{"type":"text","text":"{pem}"}}]}}}}"#),
    ];
    for (i, part) in parts.iter().enumerate() {
        add(&format!("insert into session_part values ('a',{i},?)"), &[part]);
    }
    add("insert into session_v2 values ('n','New chat','/p/cube',9000)", &[]);
    add(
        "insert into session_message values ('q','n','user',1,?,9000)",
        &[&message("what about the footer links zyxq")],
    );
    drop(db);

    let tool =
        |name: &str, args: &str| format!(r#""method":"tools/call","params":{{"name":"{name}","arguments":{args}}}"#);
    let calls = [
        r#""method":"initialize","params":{}"#.to_owned(),
        r#""method":"tools/list""#.to_owned(),
        tool("memory_search", r#"{"query":"footer links"}"#),
        tool("memory_search", r##"{"query":"href=\"#\""}"##),
        tool("memory_search", r#"{"query":"الروابط"}"#),
        tool("memory_search", r#"{"query":"secretthought selfcall"}"#),
        tool("memory_search", r#"{"query":"Module not found"}"#),
        tool("memory_read", r#"{"id":"u.0.0"}"#),
        tool("memory_read", r#"{"id":"nope"}"#),
        tool("memory_search", r##"{"query":"#"}"##),
        tool("memory_search", r#"{"query":"zyxq"}"#),
        tool("memory_search", r#"{"query":"deploy pem"}"#),
    ];
    let mut input = String::from("{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n");
    for (i, call) in calls.iter().enumerate() {
        input += &format!("{{\"jsonrpc\":\"2.0\",\"id\":{i},{call}}}\n");
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_sarissio"))
        .arg("mcp")
        .env("OPENCODE_DB", &path)
        .env("HISTORY_DB", tmp.join("none.db"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    let replies: Vec<Json> = out
        .lines()
        .map(|l| Json::parse(l).unwrap().get("result").unwrap().clone())
        .collect();
    assert_eq!(replies.len(), calls.len());
    let said: Vec<&str> = replies[2..]
        .iter()
        .map(|r| jv::text(&jv::list(r, "content")[0], "text"))
        .collect();
    assert_eq!(jv::list(&replies[1], "tools").len(), 3);
    assert!(said[0].contains("Footer work"));
    assert!(said[1].contains("soon"));
    assert!(said[2].contains("قررنا"));
    assert_eq!(
        said[3], "Nothing found in past chats.",
        "thinking and own calls skipped"
    );
    assert!(said[4].contains("failed"));
    assert!(!out.contains(&key) && said[5].contains("removed"));
    assert_eq!(said[6], "No record with that id.");
    assert!(said[7].starts_with("Give at least"));
    assert_eq!(said[8], "Nothing found in past chats.", "current question not returned");
    assert!(!out.contains("MIIFAKE") && said[9].contains("deploy.pem"));
    fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn repeats_are_merged_and_dates_bound_the_search() {
    let tmp = folder("merge");
    let path = tmp.join("t.db");
    let db = Db::open(&path).unwrap();
    db.batch(OPENCODE).unwrap();
    let add = |sql: &str, values: &[&str]| {
        let values: Vec<_> = values.iter().map(|v| (*v).into()).collect();
        db.query(sql, &values).unwrap();
    };
    // Noon UTC, so the local day is the same almost everywhere.
    let noon =
        |day: i64| (1_700_000_000_000_i64 - 1_700_000_000_000 % 86_400_000 + day * 86_400_000 + 43_200_000).to_string();
    let say = |chat: &str, id: &str, seq: i64, day: i64, text: &str| {
        let data = jv::out(&jv::obj([("text", jv::s(text))]));
        add(
            "insert into session_message values (?,?,'user',?,?,?)",
            &[id, chat, &seq.to_string(), &data, &noon(day)],
        );
    };
    for (chat, day) in [("busy", 2), ("old", 0), ("copy", 0)] {
        add("insert into session_v2 values (?,?,'/p',?)", &[chat, chat, &noon(day)]);
    }
    for i in 0..10 {
        say(
            "busy",
            &format!("b{i}"),
            i,
            2,
            &format!("astrolabe astrolabe build step {i}"),
        );
    }
    say(
        "old",
        "o1",
        1,
        0,
        "created the astrolabe repository, with a long note around it so it ranks low",
    );
    say("copy", "c1", 1, 0, "astrolabe astrolabe build step 3");
    // The newest question is left out of the search, so it is put in another chat.
    add("insert into session_v2 values ('n','now','/p',?)", &[&noon(9)]);
    say("n", "q", 1, 9, "what now");
    drop(db);

    let search = |args: &str| {
        let input = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"memory_search","arguments":{args}}}}}"#
        );
        let mut child = Command::new(env!("CARGO_BIN_EXE_sarissio"))
            .arg("mcp")
            .env("OPENCODE_DB", &path)
            .env("HISTORY_DB", tmp.join("none.db"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
        let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
        let reply = Json::parse(out.trim()).unwrap();
        jv::text(&jv::list(reply.get("result").unwrap(), "content")[0], "text").to_owned()
    };
    let day = |n: i64| {
        let db = Db::memory().unwrap();
        let row = db
            .query("select date(? / 1000, 'unixepoch')", &[noon(n).as_str().into()])
            .unwrap();
        row[0].text(0).to_owned()
    };

    // Ten hits from one chat do not push the other day out.
    let two = search(r#"{"query":"astrolabe","limit":2}"#);
    assert!(
        two.contains("created the astrolabe") && two.contains("chat: busy"),
        "{two}"
    );
    // With room left, the same chat and day gives more, and copied text shows once.
    let many = search(r#"{"query":"astrolabe","limit":12}"#);
    assert_eq!(many.matches("[id ").count(), 11, "{many}");
    assert_eq!(many.matches("build step 3").count(), 1, "{many}");
    // Both ends of a period count, and a period reads oldest first.
    let only = search(&format!(
        r#"{{"query":"astrolabe","from":"{}","to":"{}"}}"#,
        day(2),
        day(2)
    ));
    assert!(only.contains("chat: busy") && !only.contains("created the"), "{only}");
    let both = search(&format!(r#"{{"query":"astrolabe","from":"{}","limit":2}}"#, day(0)));
    assert!(
        both.find("chat: busy") > both.find("chat: old").or(both.find("chat: copy")),
        "{both}"
    );
    assert!(search(r#"{"query":"astrolabe","from":"last week"}"#).starts_with("Write dates"));
    fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn one_exchange_is_read_whole_and_ends_at_the_next_prompt() {
    let tmp = folder("turn");
    let project = tmp.join("projects/-p-cube");
    fs::create_dir_all(&project).unwrap();
    let long = "word ".repeat(2000); // stored in several pieces
    let mut chat = vec![
        line("1", "user", jv::s(long.as_str()), None),
        line(
            "2",
            "assistant",
            blocks(r#"[{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]"#),
            None,
        ),
    ];
    for n in 0..30 {
        let step = r#"[{"type":"tool_use","name":"Bash","input":{"command":"echo"}}]"#;
        chat.push(line(&format!("s{n}"), "assistant", blocks(step), None));
    }
    chat.push(line(
        "3",
        "assistant",
        blocks(&format!(r#"[{{"type":"text","text":"{long}end"}}]"#)),
        None,
    ));
    chat.push(line("4", "user", jv::s("the next prompt"), None));
    fs::write(project.join("s1.jsonl"), chat.join("\n") + "\n").unwrap();

    let store = Store {
        projects: tmp.join("projects"),
        db: tmp.join("history.db"),
    };
    store.import(&["-p-cube".into()], |_, _| {}).unwrap();
    let history = History {
        opencode: tmp.join("none.db"),
        claude: store,
    };
    let chats = history.chats().unwrap();
    let (_, rows) = history.turn(&chats[0].id).unwrap().unwrap();
    assert_eq!(
        rows.len(),
        33,
        "prompt, 31 steps, answer: none cut short, the next prompt left out"
    );
    assert_eq!(rows[0].body, long.trim());
    assert!(rows[32].body.ends_with("end"));
    let starts = history.starts(&[&chats[0].id]).unwrap();
    assert_eq!(starts[0].body.chars().count(), 300);
    assert!(history.turn("cc:999999").unwrap().is_none());

    // Chats sent by another computer are stored with its name before each record's id.
    let db = Db::open(&tmp.join("history.db")).unwrap();
    for (uid, who, body) in [
        ("opencode/mac/s9#msg1.0.0", "user", "what failed?"),
        ("opencode/mac/s9#msg2.0.0", "tool", "ran: ls\nfailed: boom"),
        ("opencode/mac/s9#msg2.1.0", "assistant", "first half, "),
        ("opencode/mac/s9#msg2.1.1", "assistant", "second half"),
    ] {
        let values = [uid.into(), "opencode/mac/s9".into(), who.into(), body.into()];
        db.query("insert into msg(uid, file, who, body) values (?1, ?2, ?3, ?4)", &values)
            .unwrap();
    }
    let first = db
        .query("select min(id) from msg where file='opencode/mac/s9'", &[])
        .unwrap()[0]
        .int(0);
    let (_, rows) = history.turn(&format!("cc:{first}")).unwrap().unwrap();
    let said: Vec<&str> = rows.iter().map(|r| r.body.as_str()).collect();
    assert_eq!(
        said,
        ["what failed?", "ran: ls\nfailed: boom", "first half, second half"]
    );
    fs::remove_dir_all(&tmp).unwrap();
}
