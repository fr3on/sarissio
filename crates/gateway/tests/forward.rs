//! The whole path, against a stand-in server.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use sarissio_gateway::config::Config;
use sarissio_gateway::Gateway;

fn start_gateway(upstream: String) -> std::net::SocketAddr {
    start(Config::new(upstream))
}

fn start(config: Config) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let gateway = Gateway::new(config);
    thread::spawn(move || gateway.serve(listener));
    address
}

/// Read a whole request, as the model server would.
fn take(stream: &TcpStream) -> (Vec<String>, Vec<u8>) {
    let request = sarissio_gateway::http::read_head(&sarissio_common::tls::Conn::plain(stream.try_clone().unwrap()))
        .unwrap()
        .read_body()
        .unwrap();
    (request.headers, request.body)
}

#[test]
fn request_arrives_and_stream_comes_back() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    let server = thread::spawn(move || {
        let (stream, _) = upstream.accept().unwrap();
        let (_, body) = take(&stream);
        let mut stream = &stream;
        for part in [
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n",
            "data: one\n\n",
            "data: two\n\n",
        ] {
            stream.write_all(part.as_bytes()).unwrap();
            stream.flush().unwrap();
        }
        String::from_utf8(body).unwrap()
    });

    let gateway_address = start_gateway(address);

    let body = r#"{"messages":[{"role":"user","content":"hi"}],"stream":true}"#;
    let mut client = TcpStream::connect(gateway_address).unwrap();
    write!(
        client,
        "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut reply = String::new();
    client.read_to_string(&mut reply).unwrap();

    assert!(reply.ends_with("data: one\n\ndata: two\n\n"), "{reply}");
    assert_eq!(server.join().unwrap(), body);
}

#[test]
fn stopping_the_client_stops_a_silent_server() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    let (tell, told) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let (stream, _) = upstream.accept().unwrap();
        take(&stream);
        tell.send(false).unwrap();
        // Say nothing, like a server still reading the prompt.
        let n = (&stream).read(&mut [0u8; 8]).unwrap_or(0);
        tell.send(n == 0).unwrap();
    });

    let mut client = TcpStream::connect(start_gateway(address)).unwrap();
    client
        .write_all(b"POST /v1/chat/completions HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}")
        .unwrap();
    assert!(!told.recv_timeout(Duration::from_secs(5)).unwrap());
    drop(client);
    assert!(told.recv_timeout(Duration::from_secs(5)).unwrap());
}

fn ask(address: std::net::SocketAddr, head: &str) -> String {
    let mut client = TcpStream::connect(address).unwrap();
    write!(client, "{head}\r\n\r\n").unwrap();
    let mut reply = String::new();
    client.read_to_string(&mut reply).unwrap();
    reply
}

#[test]
fn password_is_checked_and_not_passed_on() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    let server = thread::spawn(move || {
        let (stream, _) = upstream.accept().unwrap();
        let (headers, _) = take(&stream);
        sarissio_gateway::http::respond(
            &sarissio_common::tls::Conn::plain(stream.try_clone().unwrap()),
            "200 OK",
            "",
            "fine",
        );
        headers
    });
    let mut config = Config::new(address);
    config.key = Some("k3y".into());
    let gateway = start(config);
    assert!(ask(gateway, "GET /v1/models HTTP/1.1").starts_with("HTTP/1.1 401"));
    assert!(ask(gateway, "GET /status HTTP/1.1").starts_with("HTTP/1.1 401"));
    let reply = ask(gateway, "GET /v1/models HTTP/1.1\r\nAuthorization: Bearer k3y");
    assert!(reply.ends_with("fine"), "{reply}");
    assert!(server.join().unwrap().iter().all(|h| !h.contains("k3y")));
}

#[test]
fn status_page_loads_when_the_server_is_down() {
    let gone = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let reply = ask(start_gateway(gone.to_string()), "GET /status HTTP/1.1");
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    assert!(reply.contains("down"), "{reply}");
    let reply = ask(start_gateway(gone.to_string()), "GET /status.json HTTP/1.1");
    let body = reply.split_once("\r\n\r\n").unwrap().1;
    let json = sarissio_common::json::Json::parse(body).unwrap();
    assert!(json.get("server").is_some() && json.get("recent").is_some());
}

const HELLO: &str = "GET /v1/models HTTP/1.1";

#[test]
fn a_slow_answer_outlives_the_read_timeout() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    thread::spawn(move || {
        let (stream, _) = upstream.accept().unwrap();
        take(&stream);
        thread::sleep(Duration::from_millis(600));
        sarissio_gateway::http::respond(
            &sarissio_common::tls::Conn::plain(stream.try_clone().unwrap()),
            "200 OK",
            "",
            "late",
        );
    });
    let mut config = Config::new(address);
    config.limits.read = Duration::from_millis(150);
    let reply = ask(start(config), HELLO);
    assert!(reply.ends_with("late"), "{reply}");
}

#[test]
fn a_server_that_hangs_up_gives_502() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    thread::spawn(move || {
        let (stream, _) = upstream.accept().unwrap();
        take(&stream);
    });
    let reply = ask(start_gateway(address), HELLO);
    assert!(reply.starts_with("HTTP/1.1 502"), "{reply}");
}

/// A client being served: its headers are in, its body never comes.
const NO_BODY: &[u8] = b"POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\n\r\n";

#[test]
fn a_silent_client_holds_no_place_and_is_dropped() {
    let mut config = Config::new("127.0.0.1:9");
    config.limits.connections = 1;
    config.limits.read = Duration::from_millis(500);
    config.limits.wait = Duration::from_millis(100);
    let gateway = start(config);
    let mut idle = TcpStream::connect(gateway).unwrap();
    thread::sleep(Duration::from_millis(100));
    // Served at once: the model server here is not there.
    let reply = ask(gateway, HELLO);
    assert!(reply.starts_with("HTTP/1.1 502"), "{reply}");
    let mut reply = String::new();
    idle.read_to_string(&mut reply).unwrap();
    assert!(reply.starts_with("HTTP/1.1 400"), "{reply}");
}

#[test]
fn the_limit_holds() {
    let mut config = Config::new("127.0.0.1:9");
    config.limits.connections = 1;
    config.limits.read = Duration::from_millis(500);
    config.limits.wait = Duration::from_millis(100);
    let gateway = start(config);
    let mut slow = TcpStream::connect(gateway).unwrap();
    slow.write_all(NO_BODY).unwrap();
    thread::sleep(Duration::from_millis(100));
    let turned_away = ask(gateway, HELLO);
    assert!(turned_away.starts_with("HTTP/1.1 503"), "{turned_away}");
}

#[test]
fn one_over_the_limit_waits_its_turn() {
    let mut config = Config::new("127.0.0.1:9");
    config.limits.connections = 1;
    config.limits.read = Duration::from_millis(300);
    let gateway = start(config);
    let mut slow = TcpStream::connect(gateway).unwrap();
    slow.write_all(NO_BODY).unwrap();
    thread::sleep(Duration::from_millis(50));
    // Served when the slow client is dropped.
    let reply = ask(gateway, HELLO);
    assert!(reply.starts_with("HTTP/1.1 502"), "{reply}");
}

#[test]
fn leaving_cancels_the_work_upstream() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    let server = thread::spawn(move || {
        let (mut stream, _) = upstream.accept().unwrap();
        take(&stream);
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        stream.read(&mut [0u8; 1]).map_err(|e| e.kind())
    });
    let mut client = TcpStream::connect(start_gateway(address)).unwrap();
    write!(client, "{HELLO}\r\n\r\n").unwrap();
    thread::sleep(Duration::from_millis(200));
    drop(client);
    assert_eq!(server.join().unwrap(), Ok(0));
}

#[test]
fn bad_requests_are_refused() {
    let gateway = start_gateway("127.0.0.1:9".into());
    for head in [
        "nonsense",
        "POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2",
        "POST / HTTP/1.1\r\nContent-Length: 99999999999",
        "POST / HTTP/1.1\r\nTransfer-Encoding: chunked",
        "GET / HTTP/1.1\r\nX: a\rInjected: b",
    ] {
        let reply = ask(gateway, head);
        assert!(reply.starts_with("HTTP/1.1 400"), "{head}: {reply}");
    }
}

#[test]
fn agents_are_served_side_by_side() {
    const AGENTS: usize = 8;
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    let all_in = std::sync::Arc::new(std::sync::Barrier::new(AGENTS));
    thread::spawn(move || {
        for _ in 0..AGENTS {
            let (stream, _) = upstream.accept().unwrap();
            let all_in = all_in.clone();
            thread::spawn(move || {
                let (_, body) = take(&stream);
                // No answer until every agent's request has arrived.
                all_in.wait();
                let body = String::from_utf8(body).unwrap();
                sarissio_gateway::http::respond(
                    &sarissio_common::tls::Conn::plain(stream.try_clone().unwrap()),
                    "200 OK",
                    "",
                    &body,
                );
            });
        }
    });
    let gateway = start_gateway(address);
    let agents: Vec<_> = (0..AGENTS)
        .map(|i| {
            thread::spawn(move || {
                let body = format!(r#"{{"messages":[{{"role":"user","content":"task {i}"}}]}}"#);
                let reply = ask(
                    gateway,
                    &format!(
                        "POST /v1/chat/completions HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    ),
                );
                assert!(reply.ends_with(&body), "agent {i}: {reply}");
            })
        })
        .collect();
    for agent in agents {
        agent.join().unwrap();
    }
}

#[test]
fn admin_routes_are_not_passed_on() {
    let gateway = start_gateway("127.0.0.1:9".into());
    for head in [
        "POST /admin/reload HTTP/1.1",
        "GET /admin/fleet HTTP/1.1",
        "POST /v1/load_lora_adapter HTTP/1.1",
        "GET /v1/../admin/fleet HTTP/1.1",
        "GET /admin/fleet?x=/v1/models HTTP/1.1",
    ] {
        let reply = ask(gateway, head);
        assert!(reply.starts_with("HTTP/1.1 404"), "{head}: {reply}");
    }
}

#[test]
fn a_query_does_not_hide_a_route() {
    let gateway = start_gateway("127.0.0.1:9".into());
    let reply = ask(gateway, "POST /v1/messages?beta=true HTTP/1.1");
    assert!(reply.starts_with("HTTP/1.1 502"), "{reply}");
}

#[test]
fn a_request_in_progress_is_listed_until_it_ends() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    thread::spawn(move || {
        for stream in upstream.incoming().flatten() {
            let request =
                sarissio_gateway::http::read_head(&sarissio_common::tls::Conn::plain(stream.try_clone().unwrap()))
                    .unwrap()
                    .read_body()
                    .unwrap();
            if request.method == "POST" {
                wait.recv().unwrap();
            }
            sarissio_gateway::http::respond(
                &sarissio_common::tls::Conn::plain(stream.try_clone().unwrap()),
                "200 OK",
                "",
                "{}",
            );
        }
    });
    let gateway = start_gateway(address);
    let listed = || {
        let reply = ask(gateway, "GET /status.json HTTP/1.1");
        !reply.contains("\"active\":[]")
    };
    let chat = thread::spawn(move || {
        let body = r#"{"messages":[{"role":"user","content":"hi"}]}"#;
        ask(
            gateway,
            &format!(
                "POST /v1/chat/completions HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        )
    });
    thread::sleep(Duration::from_millis(200));
    assert!(listed());
    release.send(()).unwrap();
    chat.join().unwrap();
    assert!(!listed());
}

const BROWSER: &str = "GET /health HTTP/1.1\r\nAccept: text/html,*/*";

#[test]
fn health_is_a_page_for_a_browser_and_the_answer_for_a_program() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    thread::spawn(move || {
        for stream in upstream.incoming().flatten() {
            take(&stream);
            sarissio_gateway::http::respond(
                &sarissio_common::tls::Conn::plain(stream.try_clone().unwrap()),
                "200 OK",
                "",
                r#"{"status":"ok","models":{"<m>":"resident"}}"#,
            );
        }
    });
    let mut config = Config::new(address);
    config.key = Some("k3y".into());
    let gateway = start(config);
    // Open without the key, as health always was; the status pages are not.
    let page = ask(gateway, BROWSER);
    assert!(page.starts_with("HTTP/1.1 200") && page.contains("Ready"), "{page}");
    assert!(
        page.contains("&lt;m&gt;") && !page.contains("<m>"),
        "names are escaped: {page}"
    );
    let answer = ask(gateway, "GET /health HTTP/1.1");
    assert!(
        answer.contains(r#""status":"ok""#) && !answer.contains("<html"),
        "{answer}"
    );
    for closed in ["GET / HTTP/1.1", "GET /status HTTP/1.1"] {
        assert!(ask(gateway, closed).starts_with("HTTP/1.1 401"), "{closed}");
    }
}

#[test]
fn a_wrong_method_names_the_app_and_what_to_send() {
    let address = start_gateway("127.0.0.1:1".into());
    let reply = ask(address, "GET /v1/systemone HTTP/1.1\r\nHost: x");
    assert!(reply.starts_with("HTTP/1.1 405"), "{reply}");
    let body = reply.split_once("\r\n\r\n").unwrap().1;
    let json = sarissio_common::json::Json::parse(body).expect("JSON");
    assert_eq!(json.get("app").and_then(|a| a.as_str()), Some("Sarissio"));
    assert_eq!(json.get("method").and_then(|a| a.as_str()), Some("POST"));
    assert!(json.get("example").is_some());
}

#[test]
fn health_page_says_when_the_engine_is_down() {
    let gone = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let page = ask(start_gateway(gone.to_string()), BROWSER);
    assert!(
        page.starts_with("HTTP/1.1 503") && page.contains("Engine is down"),
        "{page}"
    );
}

/// A control helper that keeps the loaded model in a file and notes every load.
fn fake_control(name: &str, answer: &str) -> (String, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let folder = std::env::temp_dir().join(format!("switch-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("loaded"), "one.rad").unwrap();
    let script = folder.join("control");
    let text = format!(
        "#!/bin/sh\ncd '{}'\nif [ \"$1\" = models ]; then cat >/dev/null; printf '{{\"loaded\":\"%s\",\"models\":[\"one.rad\",\"two.rad\"]}}' \"$(cat loaded)\"; exit; fi\ncat >>loads; echo >>loads; sleep 0.4\n{answer}\n",
        folder.display()
    );
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    (script.display().to_string(), folder)
}

const LOADS: &str = "echo two.rad >loaded; echo '{\"ok\":true}'";

/// A model server that answers each request with the body it was given.
fn echo() -> String {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    thread::spawn(move || {
        for stream in upstream.incoming().flatten() {
            thread::spawn(move || {
                let (_, body) = take(&stream);
                let mut stream = &stream;
                if body.windows(4).any(|w| w == b"slow") {
                    thread::sleep(Duration::from_millis(900));
                }
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
                let _ = stream.write_all(&body);
            });
        }
    });
    address
}

fn post(address: std::net::SocketAddr, path: &str, body: &str) -> String {
    let mut client = TcpStream::connect(address).unwrap();
    write!(
        client,
        "POST {path} HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut reply = String::new();
    client.read_to_string(&mut reply).unwrap();
    reply
}

fn switching(control: String) -> std::net::SocketAddr {
    let mut config = Config::new(echo());
    config.control = Some(control);
    start(config)
}

fn loads(folder: &std::path::Path) -> usize {
    std::fs::read_to_string(folder.join("loads")).map_or(0, |t| t.lines().filter(|l| !l.is_empty()).count())
}

#[test]
fn naming_another_model_loads_it_once_for_all_who_wait() {
    let (control, folder) = fake_control("once", LOADS);
    let address = switching(control);
    // Nothing that should not load does.
    for body in [r#"{"model":"qwen4"}"#, r#"{"model":"claude-x"}"#, r#"{"model":"one"}"#] {
        assert!(post(address, "/v1/chat/completions", body).starts_with("HTTP/1.1 200"));
    }
    assert!(post(address, "/v1/messages/count_tokens", r#"{"model":"two"}"#).contains(r#""model":"qwen4""#));
    assert_eq!(loads(&folder), 0);

    let both: Vec<_> = (0..2)
        .map(|_| thread::spawn(move || post(address, "/v1/responses", r#"{"model":"two"}"#)))
        .collect();
    thread::sleep(Duration::from_millis(100));
    // Whatever is loaded waits for the switch; a different model is refused.
    let waiting = thread::spawn(move || post(address, "/v1/chat/completions", r#"{"model":"qwen4"}"#));
    let other = post(address, "/v1/messages", r#"{"model":"one"}"#);
    assert!(
        other.starts_with("HTTP/1.1 400") && other.contains("being loaded"),
        "{other}"
    );
    for reply in both {
        let reply = reply.join().unwrap();
        assert!(reply.contains(r#"{"model":"qwen4"}"#), "{reply}");
    }
    assert!(waiting.join().unwrap().starts_with("HTTP/1.1 200"));
    assert_eq!(loads(&folder), 1);
    let sent = std::fs::read_to_string(folder.join("loads")).unwrap();
    assert_eq!(sent.trim(), r#"{"settings":{"model":"two.rad"},"keep_stopped":true}"#);
}

#[test]
fn a_running_answer_is_not_cut_and_a_failed_load_is_told() {
    let (control, folder) = fake_control("busy", LOADS);
    let address = switching(control);
    let running = thread::spawn(move || post(address, "/v1/chat/completions", r#"{"model":"qwen4","x":"slow"}"#));
    thread::sleep(Duration::from_millis(200));
    let refused = post(address, "/v1/chat/completions", r#"{"model":"two"}"#);
    assert!(refused.contains("another request is running"), "{refused}");
    assert!(running.join().unwrap().contains("slow"));
    assert_eq!(loads(&folder), 0);

    for (name, answer, said) in [
        ("restored", r#"echo '{"restored":true,"ok":true}'"#, "did not start"),
        ("direct", r#"echo '{"busy":1}'"#, "another request"),
        ("error", r#"echo '{"error":"no such \"file\""}'"#, "no such 'file'"),
    ] {
        let (control, _) = fake_control(name, answer);
        let reply = post(switching(control), "/v1/completions", r#"{"model":"two"}"#);
        assert!(reply.starts_with("HTTP/1.1 400") && reply.contains(said), "{reply}");
    }
}

#[test]
fn the_model_list_does_not_tell_where_the_files_are() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    thread::spawn(move || {
        let (mut stream, _) = upstream.accept().unwrap();
        take(&stream);
        let body = r#"{"object":"list","data":[{"id":"qwen4","root":"/home/someone/one.rad","max_model_len":524288}]}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    let (control, _) = fake_control("list", LOADS);
    let mut config = Config::new(address);
    config.control = Some(control);
    let reply = ask(start(config), "GET /v1/models?x=1 HTTP/1.1");
    assert!(reply.contains(r#""id":"sarissio""#), "{reply}");
    assert!(!reply.contains("root") && !reply.contains("someone"), "{reply}");
    // The engine's entry and the one for each file on disk all tell the context size.
    assert_eq!(reply.matches(r#""context_length":524288"#).count(), 3, "{reply}");
}

#[test]
fn claude_code_is_given_names_it_will_list_and_can_use_them() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    thread::spawn(move || {
        let (mut stream, _) = upstream.accept().unwrap();
        take(&stream);
        let body = r#"{"object":"list","data":[{"id":"qwen4"}]}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    let (control, _) = fake_control("claude-list", LOADS);
    let mut config = Config::new(address);
    config.control = Some(control);
    let reply = ask(
        start(config),
        "GET /v1/models?limit=1000 HTTP/1.1\r\nUser-Agent: claude-code/2.1.352",
    );
    assert!(!reply.contains("claude-sarissio-sarissio"), "{reply}");
    assert!(reply.contains(r#""description":"Sarissio"#), "{reply}");
    for id in ["one", "two"] {
        assert!(reply.contains(&format!(r#""id":"claude-sarissio-{id}""#)), "{reply}");
    }

    let (control, folder) = fake_control("claude-pick", LOADS);
    let reply = post(switching(control), "/v1/messages", r#"{"model":"claude-sarissio-two"}"#);
    assert!(reply.contains(r#"{"model":"qwen4"}"#), "{reply}");
    assert_eq!(loads(&folder), 1);
}

#[test]
fn agents_own_model_names_reach_the_served_model_and_decisions_keep_theirs() {
    for (path, sent, arrives) in [
        ("/v1/messages", r#"{"model":"claude-haiku"}"#, r#"{"model":"qwen4"}"#),
        ("/v1/chat/completions/input_tokens", "{}", r#"{"model":"qwen4"}"#),
        ("/v1/systemone", r#"{"model":"d1"}"#, r#"{"model":"d1"}"#),
    ] {
        let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = upstream.local_addr().unwrap().to_string();
        let (seen, got) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let (mut stream, _) = upstream.accept().unwrap();
            seen.send(take(&stream)).unwrap();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        });
        let (control, _) = fake_control("names", LOADS);
        let mut config = Config::new(address);
        config.control = Some(control);
        let gateway = start(config);
        post(gateway, path, sent);
        let (_, body) = got.recv().unwrap();
        assert_eq!(String::from_utf8(body).unwrap(), arrives, "{path}");
        let counted = if path == "/v1/systemone" { 1 } else { 0 };
        // The count is taken just after the answer has gone, so it may lag by a moment.
        let wanted = format!(r#""decisions":{{"running":0,"total":{counted},"#);
        let told = (0..50).any(|_| {
            thread::sleep(std::time::Duration::from_millis(20));
            ask(gateway, "GET /status.json HTTP/1.1").contains(&wanted)
        });
        assert!(told, "{path}");
    }
}

#[test]
fn another_web_page_cannot_post() {
    let gateway = start_gateway("127.0.0.1:9".into());
    for head in [
        "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nOrigin: http://evil.example",
        "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nOrigin: null",
    ] {
        let reply = ask(gateway, &format!("{head}\r\nContent-Length: 0\r\n\r\n"));
        assert!(reply.starts_with("HTTP/1.1 403"), "{reply}");
    }
    let reply = ask(
        gateway,
        "POST /v1/chat/completions HTTP/1.1\r\nContent-Length : 0\r\n\r\n",
    );
    assert!(reply.starts_with("HTTP/1.1 400"), "{reply}");
}

#[test]
fn a_client_waiting_to_send_its_body_is_told_to() {
    let address = start_gateway(echo());
    let mut stream = TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let head = "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nExpect: 100-continue\r\nContent-Length: 2\r\n\r\n";
    stream.write_all(head.as_bytes()).unwrap();
    let mut got = [0u8; 25];
    stream.read_exact(&mut got).unwrap();
    assert!(got.starts_with(b"HTTP/1.1 100 Continue"));
    stream.write_all(b"{}").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
}

#[test]
fn a_body_that_is_not_an_object_is_refused() {
    let address = start_gateway(echo());
    let answer = post(address, "/v1/chat/completions", "[1,2,3]");
    assert!(answer.starts_with("HTTP/1.1 400"), "{answer}");
}

#[test]
fn a_reviewed_call_is_listed_with_no_decision_score() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    thread::spawn(move || {
        let call = r#"{"choices":[{"message":{"tool_calls":[{"id":"a","type":"function","function":{"name":"bash","arguments":"{\"command\":\"npm publish\"}"}}]}}]}"#;
        for stream in upstream.incoming() {
            let stream = stream.unwrap();
            let (_, body) = take(&stream);
            let body = String::from_utf8(body).unwrap();
            // The decision model refuses, as it does a prompt it has no room for.
            let (status, answer) = if body.contains("\"questions\"") {
                ("500 Internal Server Error", "{}")
            } else if body.contains("You review one command") {
                ("200 OK", r#"{"choices":[{"message":{"content":"PUBLISH"}}]}"#)
            } else {
                ("200 OK", call)
            };
            let conn = sarissio_common::tls::Conn::plain(stream.try_clone().unwrap());
            sarissio_gateway::http::respond(&conn, status, "", answer);
        }
    });
    let mut config = Config::new(address);
    config.review = true;
    let gateway = start(config);

    let body = r#"{"messages":[{"role":"user","content":"hi"}]}"#;
    ask(
        gateway,
        &format!(
            "POST /v1/chat/completions HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ),
    );
    let listed = (0..50).any(|_| {
        thread::sleep(Duration::from_millis(100));
        let status = ask(gateway, "GET /status.json HTTP/1.1\r\nHost: x");
        status.contains("npm publish") && status.contains("\"flagged\":true")
    });
    assert!(listed);
}

/// A stand-in for an engine: names its owner when asked, and answers one request with
/// `reply`. Gives back the body it was sent.
fn engine(owner: &'static str, reply: Vec<u8>) -> (String, thread::JoinHandle<String>) {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = upstream.local_addr().unwrap().to_string();
    let server = thread::spawn(move || loop {
        let (stream, _) = upstream.accept().unwrap();
        let (_, body) = take(&stream);
        let mut stream = &stream;
        if body.is_empty() {
            let list = format!(r#"{{"data":[{{"id":"m","owned_by":"{owner}"}}]}}"#);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", list.len());
            stream.write_all((head + &list).as_bytes()).unwrap();
            continue;
        }
        stream.write_all(&reply).unwrap();
        return String::from_utf8(body).unwrap();
    });
    (address, server)
}

fn post_to(address: std::net::SocketAddr, path: &str, body: &str) -> String {
    let mut client = TcpStream::connect(address).unwrap();
    write!(
        client,
        "POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut reply = String::new();
    client.read_to_string(&mut reply).unwrap();
    reply
}

const MARKED: &str = r#"{"messages":[{"role":"user","content":"print <tool_call>"}],"stream":true}"#;

#[test]
fn markers_reach_sglang_as_text_and_come_back_as_sent() {
    // Chunks that cut the stand-in, and an event, in two.
    let events = "data: \u{2c2}tool\n\ndata: _call> \u{2c2}\n\n".as_bytes();
    let mut reply =
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    for piece in events.chunks(7) {
        reply.extend(format!("{:x}\r\n", piece.len()).into_bytes());
        reply.extend_from_slice(piece);
        reply.extend_from_slice(b"\r\n");
    }
    reply.extend_from_slice(b"0\r\n\r\n");
    let (address, server) = engine("sglang", reply);
    let got = post_to(start_gateway(address), "/v1/chat/completions", MARKED);
    assert!(got.ends_with("\r\n\r\ndata: <tool\n\ndata: _call> <\n\n"), "{got:?}");
    assert!(!got.to_lowercase().contains("chunked"), "{got:?}");
    assert!(server.join().unwrap().contains("print \u{2c2}tool_call>"));
}

#[test]
fn a_whole_reply_is_restored_too() {
    let body = "{\"text\":\"\u{2c2}|im_end|\u{2c3}\"}";
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let (address, _server) = engine("sglang", reply.into_bytes());
    let got = post_to(start_gateway(address), "/v1/chat/completions", MARKED);
    assert!(got.ends_with("\r\n\r\n{\"text\":\"<|im_end|>\"}"), "{got:?}");
    assert!(!got.to_lowercase().contains("content-length"), "{got:?}");
}

#[test]
fn a_held_call_is_judged_with_its_markers_back() {
    let body = "{\"choices\":[{\"message\":{\"tool_calls\":[{\"function\":{\"name\":\"bash\",\"arguments\":\"{\\\"command\\\":\\\"rm -rf / # \u{2c2}tool_call>\\\"}\"}}]}}]}";
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let (address, _server) = engine("sglang", reply.into_bytes());
    let mut config = Config::new(address);
    config.hold = true;
    let got = post_to(start(config), "/v1/chat/completions", MARKED);
    assert!(got.contains("Sarissio held this step"), "{got}");
    assert!(got.contains("# <tool_call>") && !got.contains('\u{2c2}'), "{got}");
}

#[test]
fn other_engines_and_raw_prompts_are_left_alone() {
    let reply = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\ndone".to_vec();
    for (owner, path, body) in [
        ("radiance", "/v1/chat/completions", MARKED),
        ("sglang", "/v1/completions", r#"{"prompt":"<|im_start|>user"}"#),
    ] {
        let (address, server) = engine(owner, reply.clone());
        let got = post_to(start_gateway(address), path, body);
        assert!(got.ends_with("done"), "{got}");
        assert_eq!(server.join().unwrap(), body);
    }
}
