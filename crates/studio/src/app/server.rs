//! The door: every request is checked here before anything is done with it.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::net::{IpAddr, TcpListener};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::files::{self, downloads};
use super::reply::{answer_with, reply};
use super::{App, NAME};
use sarissio_common::deadline::Deadline;
use sarissio_common::tls::{self, Accepted, Certificates, Conn};

use crate::auth::same;
use crate::history::History;
use crate::jv::{self, Json};
use crate::mcp;
use crate::sync;

pub(crate) const PAGES: [&str; 11] = [
    "requests", "logs", "search", "pool", "project", "projects", "map", "models", "settings", "setup", "profile",
];
pub(crate) const MAX_BODY: usize = 1 << 20;
/// The sync program sends chats in batches.
pub(crate) const MAX_SYNC: usize = 16 << 20;
/// The longest wait for one read, and for a whole head or body.
const IDLE: Duration = Duration::from_secs(30);
const HEAD_TIME: Duration = Duration::from_secs(30);
const BODY_TIME: Duration = Duration::from_secs(120);
/// Connections served at once, in all and from one address.
pub(crate) const BUSY: (usize, usize) = (96, 24);

/// What can be asked without being signed in. Everything else needs a session.
pub(crate) const OPEN: [&str; 3] = ["/api/session", "/api/setup", "/api/login"];

impl App {
    pub(crate) fn answer(&self, stream: &Conn) -> std::io::Result<()> {
        let from = stream.tcp().peer_addr()?.ip();
        stream.tcp().set_write_timeout(Some(Duration::from_secs(30)))?;
        let mut reader = BufReader::new(Deadline::new(stream, IDLE, HEAD_TIME).take(64 * 1024));
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let mut first = line.split_whitespace();
        let (method, target) = (
            first.next().unwrap_or("").to_owned(),
            first.next().unwrap_or("").to_owned(),
        );
        let (mut host, mut token, mut length, mut session, mut origin) =
            (String::new(), String::new(), Some(0), String::new(), None);
        let mut bearer = String::new();
        let mut agent = String::new();
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 || line.trim_end().is_empty() {
                break;
            }
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match name.to_ascii_lowercase().as_str() {
                "host" => host = value.into(),
                "x-token" => token = value.into(),
                "authorization" => bearer = value.strip_prefix("Bearer ").unwrap_or("").to_owned(),
                "origin" => origin = Some(value.to_owned()),
                "user-agent" => agent = value.to_owned(),
                "content-length" => length = value.parse::<usize>().ok(),
                "cookie" => {
                    // Over TLS the cookie has another name: a browser will not let a plain
                    // page replace a Secure one.
                    let of = |name: &str| value.split(';').find_map(|c| c.trim().strip_prefix(name));
                    let kept = if stream.secure() {
                        of("sarissio_tls=")
                    } else {
                        of("sarissio=")
                    };
                    session = kept.unwrap_or("").to_owned();
                }
                _ => {}
            }
        }
        let plain = |status, message: &str| reply(stream, status, "text/plain", message.as_bytes());
        // Refuses other names pointed at this machine (DNS rebinding).
        if !self.hosts.contains(&host) {
            return plain("403 Forbidden", "wrong host");
        }
        // Agents reading the chat history: a key instead of a session, and never a browser.
        let (route, query) = target.split_once('?').unwrap_or((&target, ""));
        if route == "/mcp" {
            if !self.server || origin.is_some() || !self.auth.history_key_is(&bearer) {
                return plain("401 Unauthorized", "that history key is not right");
            }
            // There is no stream to listen on: each message is a POST with its own answer.
            if method != "POST" {
                return plain("405 Method Not Allowed", "send messages with POST");
            }
            let Some(length) = length.filter(|l| *l <= MAX_BODY) else {
                return plain("413 Payload Too Large", "too large");
            };
            let mut body = vec![0; length];
            reader.get_mut().set_limit(MAX_BODY as u64);
            reader.get_mut().get_mut().allow(BODY_TIME);
            reader.read_exact(&mut body)?;
            if !self.auth.history_key_is(&bearer) {
                return plain("401 Unauthorized", "that history key is not right");
            }
            let Some(message) = Json::parse(&String::from_utf8_lossy(&body)) else {
                return plain("400 Bad Request", "bad message");
            };
            // Online error search only for an address that asks for it.
            let web = query.split('&').any(|part| part == "web=1");
            // What a search from this machine finds, its own opencode chats included.
            return match mcp::respond(&History::from_env(), &message, web) {
                Some(answer) => reply(stream, "200 OK", "application/json", jv::out(&answer).as_bytes()),
                None => reply(stream, "202 Accepted", "text/plain", b""),
            };
        }
        // `sarissio import`: whole chats, for the same key that reads the history.
        if method == "GET" && (route == "/api/chats" || route.starts_with("/api/chats/")) {
            if !self.server || origin.is_some() || !self.auth.history_key_is(&bearer) {
                return plain("401 Unauthorized", "that history key is not right");
            }
            let Some(id) = route.strip_prefix("/api/chats/") else {
                let chats = jv::out(&sync::full_chats(&self.history.claude));
                return reply(stream, "200 OK", "application/json", chats.as_bytes());
            };
            return match sync::full_chat(&self.history.claude, id) {
                Some(chat) => reply(stream, "200 OK", "application/jsonl", &chat),
                None => plain("404 Not Found", "not found"),
            };
        }
        match method.as_str() {
            "GET" => {
                let path = target.split('?').next().unwrap_or("");
                // Only names that are really in the build: nothing else can be asked for.
                if let Some(name) = path.strip_prefix("/assets/") {
                    if let Some((_, data)) = files::ASSETS.iter().find(|a| a.0 == name) {
                        let kind = if name.ends_with(".css") {
                            "text/css"
                        } else if name.ends_with(".woff2") {
                            "font/woff2"
                        } else {
                            "text/javascript"
                        };
                        return reply(stream, "200 OK", kind, data);
                    }
                }
                if let Some(name) = path.strip_prefix("/download/") {
                    // The sync key too, so a terminal can fetch the program.
                    if !(self.auth.signed_in(&session) || self.server && self.auth.sync_key_is(&bearer)) {
                        return plain("401 Unauthorized", "sign in");
                    }
                    let Some((name, file)) = downloads().into_iter().find(|d| d.0 == name) else {
                        return plain("404 Not Found", "not found");
                    };
                    let attach = format!("Content-Disposition: attachment; filename=\"{name}\"\r\n");
                    return answer_with(
                        stream,
                        "200 OK",
                        "application/octet-stream",
                        &std::fs::read(file)?,
                        Some(attach),
                    );
                }
                // The certificate to trust for HTTPS. It is public: every handshake gives it away.
                if path == "/ca.pem" {
                    return match std::fs::read(tls::folder().join("ca.pem")) {
                        Ok(data) => answer_with(
                            stream,
                            "200 OK",
                            "application/x-pem-file",
                            &data,
                            Some("Content-Disposition: attachment; filename=\"sarissio-ca.pem\"\r\n".into()),
                        ),
                        Err(_) => plain("404 Not Found", "not found"),
                    };
                }
                // Every page of the app has its own address; they all start from the same file.
                let mut parts = path.strip_prefix('/').unwrap_or("-").split('/');
                let page = parts.next().unwrap_or("-");
                let ours =
                    path == "/" || (PAGES.contains(&page) && parts.count() <= if page == "project" { 2 } else { 1 });
                if !ours {
                    return plain("404 Not Found", "not found");
                }
                let Some(index) = files::INDEX else {
                    return plain(
                        "503 Service Unavailable",
                        "build the page first: cd web && npm run build, then cargo build",
                    );
                };
                let html = index.replace("__NAME__", NAME).replace("__TOKEN__", &self.token);
                reply(stream, "200 OK", "text/html; charset=utf-8", html.as_bytes())
            }
            // The sync program: it has a key instead of a session, and is not a browser.
            "POST" if target == "/api/agent" => {
                if !self.server || origin.is_some() || !self.auth.sync_key_is(&bearer) {
                    return plain("401 Unauthorized", "that sync key is not right");
                }
                let Some(length) = length.filter(|l| *l <= MAX_SYNC) else {
                    return plain("413 Payload Too Large", "too large");
                };
                let mut body = vec![0; length];
                reader.get_mut().set_limit(MAX_SYNC as u64);
                reader.get_mut().get_mut().allow(BODY_TIME);
                reader.read_exact(&mut body)?;
                if !self.auth.sync_key_is(&bearer) {
                    return plain("401 Unauthorized", "that sync key is not right");
                }
                let answer = Json::parse(&String::from_utf8_lossy(&body))
                    .ok_or_else(|| "bad message".to_owned())
                    .and_then(|message| sync::receive(&self.history.claude, &message))
                    .unwrap_or_else(jv::error);
                reply(stream, "200 OK", "application/json", jv::out(&answer).as_bytes())
            }
            "POST" => {
                // A browser says which page is asking: only ours may.
                let https = origin.as_ref().is_some_and(|o| o.starts_with("https://"));
                if origin.is_some_and(|o| o != format!("http://{host}") && o != format!("https://{host}")) {
                    return plain("403 Forbidden", "wrong origin");
                }
                if !same(token.as_bytes(), self.token.as_bytes()) {
                    return plain("403 Forbidden", "reload the page");
                }
                let fail = |message: String| {
                    reply(
                        stream,
                        "500 Internal Server Error",
                        "application/json",
                        jv::out(&jv::error(message)).as_bytes(),
                    )
                };
                // The gate: without a session only the sign-in calls are read at all.
                if !OPEN.contains(&target.as_str()) && !self.auth.signed_in(&session) {
                    return plain("401 Unauthorized", "sign in");
                }
                let limit = if OPEN.contains(&target.as_str()) {
                    4096
                } else {
                    MAX_BODY
                };
                let Some(length) = length.filter(|l| *l <= limit) else {
                    return fail("request too large".into());
                };
                let mut body = vec![0; length];
                // What is already buffered, then the rest from the socket.
                reader.get_mut().set_limit(MAX_BODY as u64);
                reader.get_mut().get_mut().allow(BODY_TIME);
                reader.read_exact(&mut body)?;
                if !OPEN.contains(&target.as_str()) && !self.auth.signed_in(&session) {
                    return plain("401 Unauthorized", "sign in");
                }
                let text = String::from_utf8_lossy(&body);
                let Some(body) = Json::parse(if text.is_empty() { "{}" } else { &text }) else {
                    return fail("bad request".into());
                };
                if let Some(done) = self.account(&target, &body, &session, from, &agent) {
                    let (result, mut cookie) = done.unwrap_or_else(|e| (jv::error(e), None));
                    // Behind TLS the browser must never send it in the clear.
                    if https {
                        cookie = cookie.map(|c| {
                            c.replacen("sarissio=", "sarissio_tls=", 1)
                                .replacen("; HttpOnly", "; Secure; HttpOnly", 1)
                        });
                    }
                    return answer_with(
                        stream,
                        "200 OK",
                        "application/json",
                        jv::out(&result).as_bytes(),
                        cookie,
                    );
                }
                match self.route(&target, &body) {
                    None => plain("404 Not Found", "not found"),
                    Some(Ok(result)) => reply(stream, "200 OK", "application/json", jv::out(&result).as_bytes()),
                    Some(Err(e)) => fail(e),
                }
            }
            _ => plain("501 Not Implemented", "not implemented"),
        }
    }
}

pub(crate) fn listen(app: App, address: &str) -> Result<(), String> {
    let listener = TcpListener::bind(address).map_err(|e| format!("{address}: {e}"))?;
    accept(Arc::new(app), listener, Certificates::new(Some(tls::folder())));
    Ok(())
}

pub(crate) fn accept(app: Arc<App>, listener: TcpListener, certificates: Certificates) {
    let open: Arc<Mutex<HashMap<IpAddr, usize>>> = Arc::default();
    let certificates = Arc::new(certificates);
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            // Out of file descriptors, say: asking again at once would only spin.
            std::thread::sleep(std::time::Duration::from_millis(200));
            continue;
        };
        let Ok(from) = stream.peer_addr().map(|a| a.ip()) else {
            continue;
        };
        {
            let mut open = open.lock().unwrap_or_else(|e| e.into_inner());
            if open.values().sum::<usize>() >= BUSY.0 || open.get(&from).is_some_and(|&n| n >= BUSY.1) {
                continue; // dropped: the connection closes
            }
            *open.entry(from).or_default() += 1;
        }
        let (app, open, certificates) = (app.clone(), open.clone(), certificates.clone());
        // Errors here are a browser that went away; requests carry search words, so no logs.
        std::thread::spawn(move || {
            let accepted = Conn::accept(stream, &certificates);
            if let Ok(Accepted::Ready(stream) | Accepted::Refused(stream)) = &accepted {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &accepted {
                    Ok(Accepted::Refused(_)) => {
                        reply(stream, "403 Forbidden", "text/plain", b"use https:// for this server")
                    }
                    _ => app.answer(stream),
                }));
                // Take what was not read before closing, or the answer can be lost with it.
                stream.shutdown(std::net::Shutdown::Write);
                let rest = Deadline::new(stream.tcp(), Duration::from_millis(500), Duration::from_secs(2));
                let _ = std::io::copy(&mut rest.take(MAX_BODY as u64), &mut std::io::sink());
            }
            if let Some(n) = open.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&from) {
                *n -= 1;
            }
        });
    }
}
