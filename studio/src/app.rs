//! The web app: server state, history and past chats. `app` runs it on your computer;
//! `serve` runs it on the server. Both are behind a username and password: every request
//! passes `App::answer`, which lets through only the page itself and the sign-in calls
//! until there is a session.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::auth::{random_hex, same, Auth, LASTS};
use crate::claude::Chat;
use crate::history::History;
use crate::jv::{self, list, text, Json};
use crate::studio::Remote;
use crate::sync;

mod web {
    include!(concat!(env!("OUT_DIR"), "/web.rs"));
}

const NAME: &str = "Sarissio"; // the one place to rename it
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'";
const PAGES: [&str; 7] = ["requests", "logs", "search", "pool", "models", "settings", "setup"];
const MAX_BODY: usize = 1 << 20;
/// The sync program sends chats in batches.
const MAX_SYNC: usize = 16 << 20;
/// Connections served at once, in all and from one address.
const BUSY: (usize, usize) = (96, 24);
/// What the app on your computer passes to the server, and the command that answers it there.
const SYNC_ACTIONS: [&str; 7] = ["sync", "sync-set", "sync-options", "sync-key", "map", "search", "read"];
const SYNC_ADMIN: &str = "history_search/target/release/sarissio sync-admin";
/// What can be asked without being signed in. Everything else needs a session.
const OPEN: [&str; 3] = ["/api/session", "/api/setup", "/api/login"];

#[derive(Default, Clone)]
struct Job {
    running: bool,
    done: usize,
    total: usize,
    added: i64,
    error: String,
}

impl Job {
    fn json(&self) -> Json {
        jv::obj([
            ("running", Json::Bool(self.running)),
            ("done", jv::n(self.done)),
            ("total", jv::n(self.total)),
            ("added", jv::n(self.added)),
            ("error", jv::s(self.error.clone())),
        ])
    }
}

/// A settings change waiting for, or having, its turn.
struct Apply {
    id: u64,
    args: Json,
    state: &'static str,
    message: String,
    since: Instant,
}

#[derive(Default)]
struct Queue {
    jobs: Vec<Apply>,
    working: bool,
    last: u64,
}

fn queue_json(queue: &Queue) -> Json {
    let jobs = queue.jobs.iter().map(|j| {
        jv::obj([
            ("id", jv::n(j.id)),
            ("args", j.args.clone()),
            ("state", jv::s(j.state)),
            ("message", jv::s(j.message.clone())),
            ("seconds", jv::n(j.since.elapsed().as_secs())),
        ])
    });
    jv::obj([("jobs", Json::Array(jobs.collect()))])
}

/// What the helper's answer means for the person.
fn outcome(result: &Json) -> (&'static str, String) {
    let yes = |key: &str| matches!(result.get(key), Some(Json::Bool(true)));
    if let Some(error) = result.get("error").and_then(Json::as_str) {
        return ("failed", error.to_owned());
    }
    if result.get("busy").is_some() {
        return ("busy", "Requests are running. Applying now cuts them off.".into());
    }
    if !yes("restored") {
        return ("done", "Applied.".into());
    }
    if !yes("ok") {
        return (
            "failed",
            "The engine did not start, even with the previous settings. Check the logs.".into(),
        );
    }
    if yes("rehearsed") {
        (
            "done",
            "Rollback test passed: the old settings are back and running.".into(),
        )
    } else if yes("gateway") {
        (
            "restored",
            "The gateway did not answer with these settings. The previous ones are back.".into(),
        )
    } else {
        (
            "restored",
            "The engine did not work with these settings. The previous ones are back.".into(),
        )
    }
}

/// Run what is queued, one at a time, until nothing waits.
fn work(queue: Arc<Mutex<Queue>>, remote: Arc<Remote>) {
    loop {
        let (id, args) = {
            let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
            let Some(job) = queue.jobs.iter_mut().find(|j| j.state == "queued") else {
                queue.working = false;
                return;
            };
            (job.state, job.since) = ("running", Instant::now());
            (job.id, job.args.clone())
        };
        let (state, message) = outcome(&remote.call("apply", Some(&args)));
        let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(job) = queue.jobs.iter_mut().find(|j| j.id == id) {
            (job.state, job.message, job.since) = (state, message, Instant::now());
        }
    }
}

/// The sync program for another computer: its name and where it is.
fn downloads() -> Vec<(&'static str, std::path::PathBuf)> {
    let Ok(program) = std::env::current_exe() else {
        return Vec::new();
    };
    // history_search/target/release/sarissio
    let mac = program
        .ancestors()
        .nth(3)
        .map(|root| root.join("dist/sarissio-macos-arm64"));
    let mut found: Vec<_> = mac.map(|path| ("sarissio-macos-arm64", path)).into_iter().collect();
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        found.push(("sarissio-linux-x86_64", program));
    }
    found.retain(|f| f.1.is_file());
    found
}

struct App {
    queue: Arc<Mutex<Queue>>,
    /// user@server, when the app runs on another computer.
    ssh: String,
    history: History,
    remote: Option<Arc<Remote>>,
    token: String, // only our own page knows it
    hosts: Vec<String>,
    auth: Auth,
    server: bool,
    job: Arc<Mutex<Job>>,
}

fn lock(job: &Mutex<Job>) -> MutexGuard<'_, Job> {
    job.lock().unwrap_or_else(|e| e.into_inner())
}

/// The pool page and search, over the history on this machine.
fn pool(history: &History, action: &str, body: &Json) -> Result<Json, String> {
    match action {
        "search" => history.find(text(body, "query"), "", 30).map(|hits| {
            let hits = hits.unwrap_or_default().into_iter().map(|h| {
                jv::obj([
                    ("id", jv::s(h.id)),
                    ("title", jv::s(h.title)),
                    ("folder", jv::s(h.folder)),
                    ("date", jv::s(h.date)),
                    ("who", jv::s(h.who)),
                    ("text", jv::s(h.snippet)),
                ])
            });
            jv::obj([("hits", Json::Array(hits.collect()))])
        }),
        "map" => history
            .chats()
            .map(|chats| jv::obj([("chats", Json::Array(chats.into_iter().map(chat_json).collect()))])),
        "read" => history.window(text(body, "id"), 12).map(|found| match found {
            None => jv::error("That record is gone."),
            Some((title, rows)) => {
                let rows = rows.into_iter().map(|r| {
                    jv::obj([
                        ("id", jv::s(r.id)),
                        ("date", jv::s(r.date)),
                        ("who", jv::s(r.who)),
                        ("text", jv::s(r.body)),
                    ])
                });
                jv::obj([("title", jv::s(title)), ("rows", Json::Array(rows.collect()))])
            }
        }),
        _ => Err("unknown action".into()),
    }
}

fn chat_json(c: Chat) -> Json {
    jv::obj([
        ("source", jv::s(c.source)),
        ("project", jv::s(c.project)),
        ("title", jv::s(c.title)),
        ("id", jv::s(c.id)),
        ("records", jv::n(c.records)),
        ("errors", jv::n(c.errors)),
        ("subagents", jv::n(c.subagents)),
        ("date", jv::s(c.date)),
        ("dna", Json::Array(c.dna)),
    ])
}

impl App {
    fn start_import(&self, body: &Json) -> Json {
        let names: Vec<String> = list(body, "projects")
            .iter()
            .filter_map(Json::as_str)
            .map(String::from)
            .collect();
        if names.is_empty() {
            return jv::error("Pick at least one project.");
        }
        let now = {
            let mut job = lock(&self.job);
            if job.running {
                return jv::error("An import is already running.");
            }
            *job = Job {
                running: true,
                ..Job::default()
            };
            job.json()
        };
        let (job, store) = (self.job.clone(), self.history.claude.clone());
        std::thread::spawn(move || {
            let done = std::panic::catch_unwind(|| {
                store.import(&names, |done, total| {
                    let mut job = lock(&job);
                    (job.done, job.total) = (done, total);
                })
            });
            let mut job = lock(&job);
            match done {
                Ok(Ok(added)) => job.added = added,
                Ok(Err(e)) => job.error = e, // shown on the page
                Err(_) => job.error = "the import stopped unexpectedly".into(),
            }
            job.running = false;
        });
        now
    }

    /// Add a change to the queue; it is applied in turn while the app stays usable.
    fn apply(&self, body: &Json) -> Json {
        let Some(remote) = self.remote.clone() else {
            return jv::error("Start the app with --ssh to manage the server.");
        };
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if queue.jobs.iter().filter(|j| j.state == "queued").count() >= 5 {
            return jv::error("Five changes are already waiting.");
        }
        queue.last += 1;
        let job = Apply {
            id: queue.last,
            args: body.clone(),
            state: "queued",
            message: String::new(),
            since: Instant::now(),
        };
        queue.jobs.push(job);
        // Finished ones are dropped, oldest first.
        while queue.jobs.len() > 10 && !matches!(queue.jobs[0].state, "queued" | "running") {
            queue.jobs.remove(0);
        }
        if !queue.working {
            queue.working = true;
            let shared = self.queue.clone();
            std::thread::spawn(move || work(shared, remote));
        }
        queue_json(&queue)
    }

    /// On your own computer the sync settings are the server's: ask it over SSH.
    fn on_server(&self, remote: &Remote, action: &str, body: &Json) -> Json {
        match remote.run(
            &format!("{SYNC_ADMIN} {action}"),
            jv::out(body),
            Duration::from_secs(60),
        ) {
            Ok(out) => Json::parse(&out).unwrap_or_else(|| jv::error("Cannot reach the server: bad answer")),
            Err(e) => jv::error(e),
        }
    }

    fn route(&self, path: &str, body: &Json) -> Option<Result<Json, String>> {
        if let (false, Some(remote)) = (self.server, &self.remote) {
            if let Some(action) = path.strip_prefix("/api/").filter(|a| SYNC_ACTIONS.contains(a)) {
                return Some(Ok(self.on_server(remote, action, body)));
            }
        }
        Some(match path {
            "/api/apply" => Ok(self.apply(body)),
            "/api/sync-key" => self.auth.new_sync_key().map(|key| jv::obj([("key", jv::s(key))])),
            "/api/setup-done" => self.auth.finish_setup().map(|()| jv::obj([])),
            "/api/jobs" => Ok(queue_json(&self.queue.lock().unwrap_or_else(|e| e.into_inner()))),
            "/api/studio" if text(body, "action") == "apply" => Ok(jv::error("Changes are applied through the queue.")),
            "/api/studio" => Ok(match &self.remote {
                Some(remote) => remote.call(text(body, "action"), body.get("args")),
                None => jv::error("Start the app with --ssh to manage the server."),
            }),
            "/api/search" | "/api/map" | "/api/read" => pool(&self.history, path.trim_start_matches("/api/"), body),
            "/api/projects" => self
                .history
                .claude
                .projects()
                .map(|projects| jv::obj([("projects", Json::Array(projects)), ("job", lock(&self.job).json())])),
            "/api/import" => Ok(self.start_import(body)),
            "/api/progress" => Ok(lock(&self.job).json()),
            "/api/sync" => sync::overview(&self.history.claude),
            "/api/sync-set" => sync::choose(&self.history.claude, body),
            "/api/sync-options" => sync::options(&self.history.claude, body),
            "/api/delete" => {
                let job = lock(&self.job);
                if job.running {
                    Ok(jv::error("Wait for the import to finish."))
                } else {
                    self.history.claude.delete(text(body, "project")).map(|()| jv::obj([]))
                }
            }
            _ => return None,
        })
    }

    /// The sign-in calls: what each answers, and the session cookie it sets.
    fn account(
        &self,
        path: &str,
        body: &Json,
        session: &str,
        from: IpAddr,
    ) -> Option<Result<(Json, Option<String>), String>> {
        let cookie = |token: &str, age: Option<u64>| {
            let age = age.map_or_else(String::new, |a| format!("; Max-Age={a}"));
            Some(format!(
                "Set-Cookie: sarissio={token}; HttpOnly; SameSite=Strict; Path=/{age}\r\n"
            ))
        };
        let keep = !matches!(body.get("remember"), Some(Json::Bool(false)));
        let began = |token: String| (jv::obj([]), cookie(&token, keep.then_some(LASTS.as_secs())));
        Some(match path {
            "/api/session" => self.auth.name().map(|name| {
                let signed_in = self.auth.signed_in(session);
                let state = jv::obj([
                    ("server", Json::Bool(self.server)),
                    ("has_account", Json::Bool(name.is_some())),
                    ("signed_in", Json::Bool(signed_in)),
                    // Who it is, only to someone signed in.
                    ("account", name.clone().filter(|_| signed_in).map_or(Json::Null, jv::s)),
                    ("set_up", Json::Bool(self.auth.set_up())),
                    ("ssh", jv::s(if signed_in { self.ssh.clone() } else { String::new() })),
                    (
                        "downloads",
                        Json::Array(if signed_in {
                            downloads().into_iter().map(|d| jv::s(d.0)).collect()
                        } else {
                            Vec::new()
                        }),
                    ),
                    (
                        "code_file",
                        if name.is_some() {
                            Json::Null
                        } else {
                            jv::s(self.auth.code_file().display().to_string())
                        },
                    ),
                ]);
                (state, None)
            }),
            "/api/setup" => self
                .auth
                .create(from, text(body, "name"), text(body, "password"), text(body, "code"))
                .map(began),
            "/api/login" => self
                .auth
                .sign_in(from, text(body, "name"), text(body, "password"))
                .map(began),
            "/api/logout" => {
                self.auth.end(session);
                Ok((jv::obj([]), cookie("", Some(0))))
            }
            _ => return None,
        })
    }

    fn answer(&self, stream: &TcpStream) -> std::io::Result<()> {
        let from = stream.peer_addr()?.ip();
        stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        stream.set_write_timeout(Some(Duration::from_secs(30)))?;
        let mut reader = BufReader::new(stream.take(64 * 1024));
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
                "content-length" => length = value.parse::<usize>().ok(),
                "cookie" => {
                    session = value
                        .split(';')
                        .find_map(|c| c.trim().strip_prefix("sarissio="))
                        .unwrap_or("")
                        .to_owned();
                }
                _ => {}
            }
        }
        let plain = |status, message: &str| reply(stream, status, "text/plain", message.as_bytes());
        // Refuses other names pointed at this machine (DNS rebinding).
        if !self.hosts.contains(&host) {
            return plain("403 Forbidden", "wrong host");
        }
        match method.as_str() {
            "GET" => {
                let path = target.split('?').next().unwrap_or("");
                // Only names that are really in the build: nothing else can be asked for.
                if let Some(name) = path.strip_prefix("/assets/") {
                    if let Some((_, data)) = web::ASSETS.iter().find(|a| a.0 == name) {
                        let kind = if name.ends_with(".css") {
                            "text/css"
                        } else {
                            "text/javascript"
                        };
                        return reply(stream, "200 OK", kind, data);
                    }
                }
                if let Some(name) = path.strip_prefix("/download/") {
                    if !self.auth.signed_in(&session) {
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
                // Every page of the app has its own address; they all start from the same file.
                let mut parts = path.strip_prefix('/').unwrap_or("-").split('/');
                let page = parts.next().unwrap_or("-");
                let ours = path == "/" || (PAGES.contains(&page) && parts.count() <= 1);
                if !ours {
                    return plain("404 Not Found", "not found");
                }
                let Some(index) = web::INDEX else {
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
                reader.read_exact(&mut body)?;
                let answer = Json::parse(&String::from_utf8_lossy(&body))
                    .ok_or_else(|| "bad message".to_owned())
                    .and_then(|message| sync::receive(&self.history.claude, &message))
                    .unwrap_or_else(jv::error);
                reply(stream, "200 OK", "application/json", jv::out(&answer).as_bytes())
            }
            "POST" => {
                // A browser says which page is asking: only ours may.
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
                reader.read_exact(&mut body)?;
                let text = String::from_utf8_lossy(&body);
                let Some(body) = Json::parse(if text.is_empty() { "{}" } else { &text }) else {
                    return fail("bad request".into());
                };
                if let Some(done) = self.account(&target, &body, &session, from) {
                    let (result, cookie) = done.unwrap_or_else(|e| (jv::error(e), None));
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

fn reply(stream: &TcpStream, status: &str, kind: &str, data: &[u8]) -> std::io::Result<()> {
    answer_with(stream, status, kind, data, None)
}

fn answer_with(
    mut stream: &TcpStream,
    status: &str,
    kind: &str,
    data: &[u8],
    extra: Option<String>,
) -> std::io::Result<()> {
    let extra = extra.unwrap_or_default(); // whole header lines
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n{extra}\
         Content-Security-Policy: {CSP}\r\nX-Frame-Options: DENY\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        data.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(data)
}

/// `sarissio sync-admin ACTION`, on the server: for the app on your computer, over SSH.
pub fn sync_admin(args: &[String]) -> Result<(), String> {
    let mut input = String::new();
    std::io::stdin()
        .take(MAX_BODY as u64)
        .read_to_string(&mut input)
        .map_err(|e| e.to_string())?;
    let body = Json::parse(&input).ok_or("bad message")?;
    let history = History::from_env();
    let store = &history.claude;
    let answer = match args.first().map(String::as_str) {
        Some(action @ ("map" | "search" | "read")) => pool(&history, action, &body),
        Some("sync") => sync::overview(store),
        Some("sync-set") => sync::choose(store, &body),
        Some("sync-options") => sync::options(store, &body),
        Some("sync-key") => Auth::new(data_folder())?
            .new_sync_key()
            .map(|key| jv::obj([("key", jv::s(key))])),
        _ => Err("unknown action".into()),
    };
    print!("{}", jv::out(&answer.unwrap_or_else(jv::error)));
    Ok(())
}

/// `sarissio reset-account`, on the machine itself.
pub fn reset_account() -> Result<(), String> {
    let code = Auth::reset(&data_folder())?;
    println!(
        "The account is removed. Restart the app, then create a new one with the code in:\n{}",
        code.display()
    );
    Ok(())
}

/// Where the app keeps its account.
fn data_folder() -> std::path::PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    std::env::var_os("SARISSIO_DATA").map_or_else(
        || std::path::Path::new(&home).join(".local/share/sarissio/app"),
        Into::into,
    )
}

fn listen(app: App, address: &str) -> Result<(), String> {
    let listener = TcpListener::bind(address).map_err(|e| format!("{address}: {e}"))?;
    accept(Arc::new(app), listener);
    Ok(())
}

fn accept(app: Arc<App>, listener: TcpListener) {
    let open: Arc<Mutex<HashMap<IpAddr, usize>>> = Arc::default();
    for stream in listener.incoming().flatten() {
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
        let (app, open) = (app.clone(), open.clone());
        // Errors here are a browser that went away; requests carry search words, so no logs.
        std::thread::spawn(move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.answer(&stream)));
            // Take what was not read before closing, or the answer can be lost with it.
            let _ = stream.shutdown(std::net::Shutdown::Write);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            let _ = std::io::copy(&mut (&stream).take(MAX_BODY as u64), &mut std::io::sink());
            if let Some(n) = open.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&from) {
                *n -= 1;
            }
        });
    }
}

/// `serve`: the web app on the server itself, for any computer on the network.
pub fn serve(args: &[String]) -> Result<(), String> {
    let (mut address, mut names) = (String::new(), Vec::new());
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().cloned().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--listen" => address = value()?,
            "--name" => names.push(value()?),
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    let ip: std::net::SocketAddr = address.parse().map_err(|_| "--listen address:port is required")?;
    if ip.ip().is_unspecified() {
        return Err("name one address to listen on".into());
    }
    names.push(address.clone());
    let mut history = History::from_env();
    history.opencode = std::path::PathBuf::new(); // chats arrive through sync
    let app = App {
        history,
        remote: Some(Arc::new(Remote::here())),
        queue: Arc::default(),
        ssh: String::new(),
        token: random_hex(24)?,
        hosts: names,
        auth: Auth::new(data_folder())?,
        server: true,
        job: Arc::default(),
    };
    println!("{NAME} on http://{address}/");
    listen(app, &address)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let env = |name: &str| std::env::var(name).unwrap_or_default();
    let (mut ssh, mut key, mut port, mut open) = (env("AGENT_SSH"), env("AGENT_SSH_KEY"), 25602u16, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().cloned().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--ssh" => ssh = value()?,
            "--ssh-key" => key = value()?,
            "--port" => port = value()?.parse().map_err(|_| "bad port")?,
            "--open" => open = true,
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    let app = App {
        history: History::from_env(),
        remote: (!ssh.is_empty())
            .then(|| Remote::new(&ssh, &key))
            .transpose()?
            .map(Arc::new),
        queue: Arc::default(),
        ssh: ssh.clone(),
        token: random_hex(24)?,
        hosts: vec![format!("127.0.0.1:{port}"), format!("localhost:{port}")],
        auth: Auth::new(data_folder())?,
        server: false,
        job: Arc::default(),
    };
    let url = format!("http://127.0.0.1:{port}/");
    println!("{NAME} on {url}");
    if open {
        let _ = std::process::Command::new("open").arg(&url).status();
    }
    listen(app, &format!("127.0.0.1:{port}"))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let code = std::fs::read_to_string(app.auth.code_file()).unwrap();
        std::thread::spawn(move || accept(Arc::new(app), listener));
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
        assert!(
            !ask("/api/session", token, "{}").contains("\"me\""),
            "the name is told to strangers"
        );
        ask("/api/logout", &signed, "{}");
        assert!(ask("/api/map", &signed, "{}").starts_with("HTTP/1.1 401"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
