//! A small gateway between coding agents and an OpenAI-compatible model server.
//!
//! `server` accepts, `routes` decides what a request may do, `rewrite` changes chat
//! requests, `http` passes them on, and `views` shows what has happened.

pub mod auth;
pub mod config;
pub mod engine;
pub mod engine_log;
pub mod http;
pub mod rewrite;
pub mod routes;
mod sampler;
mod server;
pub mod stats;
mod views;

use std::io;
use std::net::TcpStream;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use sarissio_common::history;
use sarissio_common::json::Json;

use config::Config;
use rewrite::{Report, Rewriter};
use routes::Route;
use stats::Stats;

pub struct Gateway {
    config: Config,
    rewriter: Mutex<Rewriter>,
    stats: Mutex<Stats>,
    active: AtomicUsize,
}

/// A thread that panicked must not take the others down with it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl Gateway {
    pub fn new(config: Config) -> Arc<Self> {
        Arc::new(Self {
            config,
            rewriter: Mutex::default(),
            stats: Mutex::default(),
            active: AtomicUsize::new(0),
        })
    }

    fn handle(&self, client: &TcpStream) {
        let limits = self.config.limits;
        if client.set_read_timeout(Some(limits.read)).is_err() || client.set_write_timeout(Some(limits.write)).is_err()
        {
            return;
        }
        let head = match http::read_head(client) {
            Ok(head) => head,
            Err(e) => return refuse(client, &e),
        };
        // The password is checked before the body is read.
        if let Some(key) = &self.config.key {
            if !Route::open(&head.path) && !auth::allowed(&head.headers, key) {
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
        let upstream = &self.config.upstream;
        let html = "Content-Type: text/html; charset=utf-8\r\n";
        match Route::of(&request.method, &request.path, &request.headers) {
            Route::HealthPage => {
                let (up, page) = views::health::render(upstream);
                let status = if up { "200 OK" } else { "503 Service Unavailable" };
                http::respond(client, status, html, &page);
            }
            Route::StatusPage => http::respond(client, "200 OK", html, &views::status::render(&self.stats, upstream)),
            Route::StatusJson => {
                let body = views::json::render(&self.stats, upstream);
                http::respond(client, "200 OK", "Content-Type: application/json\r\n", &body);
            }
            Route::Engine => self.pass_on(client, request),
            Route::WrongMethod => {
                let hint = "this address is for agents: a browser visit cannot use it (wrong request method)";
                http::respond_error(client, "405 Method Not Allowed", hint);
            }
            Route::Unknown => http::respond_error(client, "404 Not Found", "not offered here"),
        }
    }

    fn pass_on(&self, client: &TcpStream, mut request: http::Request) {
        let chat = request.method == "POST" && request.path.ends_with("/chat/completions");
        let report = if chat { self.rewrite(&mut request.body) } else { None };
        // The answer may take minutes to start, and the same socket is watched
        // for the client leaving, so the read timeout has to go.
        if client.set_read_timeout(None).is_err() {
            return;
        }
        let start = Instant::now();
        // The other ways of asking for an answer are only listed while they run.
        let other = (request.method == "POST")
            .then(|| request.path.split('?').next().unwrap_or_default())
            .filter(|path| matches!(*path, "/v1/messages" | "/v1/responses"))
            .and_then(|_| std::str::from_utf8(&request.body).ok().and_then(Json::parse))
            .map(|json| rewrite::measure(&json));
        let id = report
            .as_ref()
            .or(other.as_ref())
            .map(|r| lock(&self.stats).start(stats::agent(&request.headers), r));
        // Every request for an answer is kept in the history, whichever API it uses.
        let asked = (request.method == "POST").then(|| request.path.split('?').next().unwrap_or_default().to_owned());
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
                let entry = stats::entry(&path, report.as_ref(), outcome.first_byte, start.elapsed(), ok);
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
