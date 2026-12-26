//! The gate is tried from outside, over a real socket.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

use super::jobs::outcome;
use super::server::accept;
use super::App;
use crate::auth::Auth;
use crate::history::History;
use crate::jv::Json;

#[test]
fn the_helper_answer_is_told_as_it_was() {
    let state = |reply: &str| outcome(&Json::parse(reply).unwrap()).0;
    assert_eq!(state(r#"{"ok":true}"#), "done");
    assert_eq!(state(r#"{"restored":true,"ok":true}"#), "restored");
    assert_eq!(state(r#"{"restored":true,"rehearsed":true,"ok":true}"#), "done");
    assert_eq!(state(r#"{"restored":true,"ok":false}"#), "failed");
    assert_eq!(state(r#"{"busy":2}"#), "busy");
    assert_eq!(state(r#"{"error":"no"}"#), "failed");
}

#[test]
fn nothing_is_open_without_a_session() {
    let folder = std::env::temp_dir().join(format!("gate-{}", std::process::id()));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let mut history = History::from_env();
    history.opencode = Default::default();
    history.claude = crate::claude::Store {
        projects: folder.join("none"),
        db: folder.join("history.db"),
    };
    let app = App {
        history,
        remote: None,
        token: "t".into(),
        hosts: vec![address.clone()],
        auth: Auth::new(folder.clone()).unwrap(),
        server: true,
        queue: Arc::default(),
        ssh: String::new(),
        job: Arc::default(),
    };
    let sync = app.auth.new_sync_key().unwrap();
    let reading = app.auth.new_history_key().unwrap();
    let code = std::fs::read_to_string(app.auth.code_file()).unwrap();
    std::thread::spawn(move || accept(Arc::new(app), listener, sarissio_common::tls::Certificates::new(None)));
    let ask = |path: &str, extra: &str, body: &str| {
        let mut stream = TcpStream::connect(&address).unwrap();
        write!(
            stream,
            "POST {path} HTTP/1.1\r\nHost: {address}\r\n{extra}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    };
    let token = "X-Token: t\r\n";
    for path in [
        "studio",
        "search",
        "map",
        "read",
        "asks",
        "turn",
        "projects",
        "import",
        "progress",
        "sync",
        "sync-set",
        "sync-options",
        "apply",
        "jobs",
        "setup-done",
        "sync-key",
        "history-key",
        "delete",
        "logout",
        "unknown",
    ] {
        assert!(
            ask(&format!("/api/{path}"), token, "{}").starts_with("HTTP/1.1 401"),
            "{path} is open"
        );
        let forged = format!("{token}Cookie: sarissio=guess\r\n");
        assert!(
            ask(&format!("/api/{path}"), &forged, "{}").starts_with("HTTP/1.1 401"),
            "{path} takes any cookie"
        );
    }
    assert!(
        ask("/api/session", "", "{}").starts_with("HTTP/1.1 403"),
        "no page token"
    );
    // The sync program's key opens its own call and nothing else.
    let keyed = format!("Authorization: Bearer {sync}\r\n");
    assert!(ask("/api/agent", "", "{}").starts_with("HTTP/1.1 401"), "no key");
    assert!(
        ask("/api/agent", "Authorization: Bearer 00\r\n", "{}").starts_with("HTTP/1.1 401"),
        "wrong key"
    );
    assert!(
        ask("/api/agent", &format!("{keyed}Origin: http://{address}\r\n"), "{}").starts_with("HTTP/1.1 401"),
        "a browser"
    );
    let taken = ask("/api/agent", &keyed, r#"{"computer":"mac"}"#);
    assert!(
        taken.starts_with("HTTP/1.1 200") && taken.contains("\"enabled\""),
        "{taken}"
    );
    assert!(
        ask("/api/map", &format!("{token}{keyed}"), "{}").starts_with("HTTP/1.1 401"),
        "the key is not a session"
    );
    // The history key opens `/mcp` and nothing else; the sync key does not open it.
    let read = format!("Authorization: Bearer {reading}\r\n");
    let list = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    for (who, extra) in [
        ("nobody", String::new()),
        ("the sync key", keyed.clone()),
        ("a session token", token.to_owned()),
        ("a browser", format!("{read}Origin: http://{address}\r\n")),
    ] {
        assert!(ask("/mcp", &extra, list).starts_with("HTTP/1.1 401"), "{who}");
    }
    assert!(
        ask("/api/agent", &read, "{}").starts_with("HTTP/1.1 401"),
        "it cannot write"
    );
    let plain = ask("/mcp", &read, list);
    assert!(
        plain.starts_with("HTTP/1.1 200") && plain.contains("\"memory_search\"") && !plain.contains("error_search"),
        "{plain}"
    );
    assert!(
        ask("/mcp?web=1", &read, list).contains("error_search"),
        "asked for online search"
    );
    let note = ask(
        "/mcp",
        &read,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    );
    assert!(note.starts_with("HTTP/1.1 202"), "{note}");
    let mut stream = TcpStream::connect(&address).unwrap();
    write!(stream, "GET /mcp HTTP/1.1\r\nHost: {address}\r\n{read}\r\n").unwrap();
    let mut got = String::new();
    stream.read_to_string(&mut got).unwrap();
    assert!(got.starts_with("HTTP/1.1 405"), "{got}");

    let elsewhere = format!("{token}Origin: http://evil.example\r\n");
    assert!(ask("/api/session", &elsewhere, "{}").starts_with("HTTP/1.1 403"));
    let made = ask(
        "/api/setup",
        token,
        &format!(
            "{{\"name\":\"me\",\"password\":\"long enough\",\"code\":\"{}\"}}",
            code.trim()
        ),
    );
    let cookie = made
        .lines()
        .find_map(|l| l.strip_prefix("Set-Cookie: "))
        .expect("a session")
        .split(';')
        .next()
        .unwrap();
    let signed = format!("{token}Cookie: {cookie}\r\n");
    assert!(ask("/api/map", &signed, "{}").starts_with("HTTP/1.1 200"));
    // Signed in, each of the history's lookups is really answered.
    for path in ["/api/search", "/api/map", "/api/read", "/api/asks", "/api/turn"] {
        let answer = ask(path, &signed, r#"{"query":"x","id":"cc:1","ids":[]}"#);
        assert!(answer.starts_with("HTTP/1.1 200"), "{path}: {answer}");
    }
    assert!(
        !ask("/api/session", token, "{}").contains("\"me\""),
        "the name is told to strangers"
    );
    ask("/api/logout", &signed, "{}");
    assert!(ask("/api/map", &signed, "{}").starts_with("HTTP/1.1 401"));
    std::fs::remove_dir_all(folder).unwrap();
}
