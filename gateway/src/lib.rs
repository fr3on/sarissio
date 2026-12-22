//! A small proxy between a coding agent and an OpenAI-compatible server.

pub mod auth;
pub mod config;
pub mod engine_log;
pub mod gpu;
pub mod history;
pub mod http;
pub mod json;
pub mod rewrite;
pub mod sqlite;
pub mod status;

use std::io;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use config::Config;
use json::Json;
use rewrite::{Report, Rewriter};
use status::Stats;

pub struct Proxy {
    config: Config,
    rewriter: Mutex<Rewriter>,
    stats: Mutex<Stats>,
    active: AtomicUsize,
}

/// A thread that panicked must not take the others down with it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// Counts a connection for as long as it lives.
struct Slot(Arc<Proxy>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What may be asked of the model server. Its admin routes (reload, adapters,
/// fleet control) share the port and must not be reachable from the network.
const PASSED_ON: [(&str, &str); 9] = [
    ("GET", "/health"),
    ("GET", "/v1/models"),
    ("GET", "/metrics"),
    ("POST", "/v1/chat/completions"),
    ("POST", "/v1/chat/completions/input_tokens"),
    ("POST", "/v1/completions"),
    ("POST", "/v1/messages"),
    ("POST", "/v1/messages/count_tokens"),
    ("POST", "/v1/embeddings"),
];

impl Proxy {
    pub fn new(config: Config) -> Arc<Self> {
        Arc::new(Self {
            config,
            rewriter: Mutex::default(),
            stats: Mutex::default(),
            active: AtomicUsize::new(0),
        })
    }

    /// Accept connections forever, one thread each.
    pub fn serve(self: Arc<Self>, listener: TcpListener) {
        if let Some(folder) = self.config.history.clone() {
            history::add(&folder, "events", vec![("what", Json::String("gateway started".into()))]);
            let upstream = self.config.upstream.clone();
            thread::spawn(move || status::sample(&folder, &upstream));
        }
        for client in listener.incoming() {
            let client = match client {
                Ok(client) => client,
                Err(e) => {
                    // Usually out of file handles; do not spin on it.
                    eprintln!("accept: {e}");
                    thread::sleep(Duration::from_millis(200));
                    continue;
                }
            };
            let full = self.active.fetch_add(1, Ordering::SeqCst) >= self.config.limits.connections;
            let slot = Slot(Arc::clone(&self));
            if full {
                http::respond_error(&client, "503 Service Unavailable", "too many requests");
                http::linger(&client);
                continue;
            }
            if let Err(e) = thread::Builder::new().spawn(move || slot.0.handle(&client)) {
                eprintln!("cannot start a thread: {e}");
            }
        }
    }

    fn handle(&self, client: &TcpStream) {
        let limits = self.config.limits;
        if client.set_read_timeout(Some(limits.read)).is_err()
            || client.set_write_timeout(Some(limits.write)).is_err()
        {
            return;
        }
        let head = match http::read_head(client) {
            Ok(head) => head,
            Err(e) => return refuse(client, &e),
        };
        // The password is checked before the body is read.
        if let Some(key) = &self.config.key {
            // Health stays open so that scripts can tell the server is up.
            if head.path != "/health" && !auth::allowed(&head.headers, key) {
                http::respond(
                    client,
                    "401 Unauthorized",
                    "WWW-Authenticate: Basic realm=\"agent server\"\r\n",
                    "password needed\n",
                );
                return http::linger(client);
            }
        }
        let mut request = match head.read_body() {
            Ok(request) => request,
            Err(e) => return refuse(client, &e),
        };
        if self.config.key.is_some() {
            request.headers.retain(|h| !auth::is_authorization(h));
        }
        if request.method == "GET" && request.path == "/status" {
            let page = status::page(&self.stats, &self.config.upstream);
            let html = "Content-Type: text/html; charset=utf-8\r\n";
            return http::respond(client, "200 OK", html, &page);
        }
        if request.method == "GET" && request.path == "/status.json" {
            let body = status::json(&self.stats, &self.config.upstream);
            return http::respond(
                client,
                "200 OK",
                "Content-Type: application/json\r\n",
                &body,
            );
        }
        // Clients add queries (Claude Code asks for ?beta=true); the path decides.
        let route = request.path.split('?').next().unwrap_or_default();
        if !PASSED_ON.contains(&(request.method.as_str(), route)) {
            if PASSED_ON.iter().any(|(_, known)| *known == route) {
                let hint = "this address is for agents: a browser visit cannot use it (wrong request method)";
                return http::respond_error(client, "405 Method Not Allowed", hint);
            }
            return http::respond_error(client, "404 Not Found", "not offered here");
        }
        self.pass_on(client, request);
    }

    fn pass_on(&self, client: &TcpStream, mut request: http::Request) {
        let chat = request.method == "POST" && request.path.ends_with("/chat/completions");
        let report = if chat {
            self.rewrite(&mut request.body)
        } else {
            None
        };
        // The answer may take minutes to start, and the same socket is watched
        // for the client leaving, so the read timeout has to go.
        if client.set_read_timeout(None).is_err() {
            return;
        }
        let start = Instant::now();
        let id = report.as_ref().map(|r| lock(&self.stats).start(r));
        // Every request for an answer is kept in the history, whichever API it uses.
        let asked = (request.method == "POST").then(|| {
            request.path.split('?').next().unwrap_or_default().to_owned()
        });
        let outcome = http::forward(client, &self.config.upstream, &request, &|| {
            if let Some(id) = id {
                lock(&self.stats).writing(id);
            }
        });
        if let Some(id) = id {
            lock(&self.stats).finish(id);
        }
        if let Some(e) = &outcome.error {
            eprintln!("{} {}: {e}", request.method, request.path);
            if outcome.first_byte.is_none() {
                http::respond_error(client, "502 Bad Gateway", "the model server did not answer");
            }
        }
        http::close(client);
        let ok = outcome.error.is_none() && outcome.status.is_some_and(|s| s < 400);
        if let (Some(folder), Some(path)) = (&self.config.history, asked) {
            if !path.ends_with("tokens") {
                let entry = status::entry(&path, report.as_ref(), outcome.first_byte, start.elapsed(), ok);
                history::add(folder, "requests", entry);
            }
        }
        if let Some(report) = report {
            lock(&self.stats).record(report, outcome.first_byte, start.elapsed(), ok);
        }
    }

    /// A body that cannot be understood is passed on as it is.
    fn rewrite(&self, body: &mut Vec<u8>) -> Option<Report> {
        let mut json = std::str::from_utf8(body).ok().and_then(Json::parse)?;
        let r = lock(&self.rewriter).apply(&mut json, &self.config.options)?;
        // Counts only: message text is never logged.
        eprintln!(
            "chat: {} messages, ~{}k tokens, pruned before {}: {} thoughts, {} repeats{}",
            r.messages,
            r.estimate / 1000,
            r.cut,
            r.thoughts_dropped,
            r.repeats_dropped,
            if r.effort_pinned {
                ", effort kept as first set"
            } else {
                ""
            }
        );
        let mut out = String::with_capacity(body.len());
        json.write(&mut out);
        *body = out.into_bytes();
        Some(r)
    }
}

fn refuse(client: &TcpStream, error: &io::Error) {
    http::respond_error(client, "400 Bad Request", &error.kind().to_string());
    http::linger(client);
}
