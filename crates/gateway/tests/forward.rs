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
    let request = sarissio_gateway::http::read_head(stream).unwrap().read_body().unwrap();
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
        sarissio_gateway::http::respond(&stream, "200 OK", "", "fine");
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
        sarissio_gateway::http::respond(&stream, "200 OK", "", "late");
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

#[test]
fn a_silent_client_is_dropped_and_the_limit_holds() {
    let mut config = Config::new("127.0.0.1:9");
    config.limits.connections = 1;
    config.limits.read = Duration::from_millis(500);
    let gateway = start(config);
    let mut idle = TcpStream::connect(gateway).unwrap();
    thread::sleep(Duration::from_millis(100));
    let turned_away = ask(gateway, HELLO);
    assert!(turned_away.starts_with("HTTP/1.1 503"), "{turned_away}");
    let mut reply = String::new();
    idle.read_to_string(&mut reply).unwrap();
    assert!(reply.starts_with("HTTP/1.1 400"), "{reply}");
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
                sarissio_gateway::http::respond(&stream, "200 OK", "", &body);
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
            let request = sarissio_gateway::http::read_head(&stream).unwrap().read_body().unwrap();
            if request.method == "POST" {
                wait.recv().unwrap();
            }
            sarissio_gateway::http::respond(&stream, "200 OK", "", "{}");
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
            sarissio_gateway::http::respond(&stream, "200 OK", "", r#"{"status":"ok","models":{"<m>":"resident"}}"#);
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
fn health_page_says_when_the_engine_is_down() {
    let gone = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let page = ask(start_gateway(gone.to_string()), BROWSER);
    assert!(
        page.starts_with("HTTP/1.1 503") && page.contains("Engine is down"),
        "{page}"
    );
}
