//! The program on your computer: `sarissio sync`.

use std::io::IsTerminal as _;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sarissio_common::tls::{
    self,
    rustls::{pki_types::ServerName, ClientConfig, ClientConnection, StreamOwned},
};

use super::screen::{chats as counted, Screen};
use super::service;
use super::sources::{ClaudeCode, Opencode, Source};
use super::store::number;
use super::upload;
use crate::history::History;
use crate::jv::{self, list, text, Json};

const BATCH: usize = 2 << 20;

/// How often the agent asks whether there is anything to do.
const CHECK: Duration = Duration::from_secs(15);

struct Agent {
    /// host:port of the web app.
    server: String,
    /// Set for an https:// address.
    tls: Option<Arc<ClientConfig>>,
    key: String,
    computer: String,
    history: History,
    /// Lists the projects whose whole session files are sent too.
    full: PathBuf,
}

impl Agent {
    fn send(&self, mut fields: Vec<(&str, Json)>) -> Result<Json, String> {
        fields.push(("computer", jv::s(self.computer.clone())));
        let message = Json::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
        let body = jv::out(&message);
        let answer = call(&self.server, self.tls.as_ref(), &self.key, "POST", "/api/agent", &body)?;
        let answer = Json::parse(&answer).ok_or("the server's answer was not understood")?;
        match text(&answer, "error") {
            "" => Ok(answer),
            error => Err(error.into()),
        }
    }

    /// One round; returns how many chats were sent, from how many switched-on projects.
    fn round(&self, progress: impl Fn(usize, usize)) -> Result<(usize, usize), String> {
        let opencode = Opencode::read(&self.history)?;
        let mut tools: [Box<dyn Source + '_>; 2] = [Box::new(ClaudeCode(&self.history.claude)), Box::new(opencode)];
        let mut sources = Vec::new();
        for tool in &tools {
            for project in tool.projects()? {
                sources.push(jv::obj([
                    ("tool", jv::s(tool.tool())),
                    ("project", jv::s(project.name)),
                    ("chats", jv::n(project.chats)),
                    ("bytes", jv::n(project.bytes)),
                ]));
            }
        }
        let answer = self.send(vec![("sources", Json::Array(sources))])?;
        let stamps = answer.get("stamps").cloned().unwrap_or(Json::Null);
        let skip = text(&answer, "conflict") == "skip";
        let mut chats = Vec::new();
        for tool in &mut tools {
            let enabled: Vec<String> = list(&answer, "enabled")
                .iter()
                .filter(|e| text(e, "tool") == tool.tool())
                .map(|e| text(e, "project").to_owned())
                .collect();
            chats.extend(tool.changed(&enabled, &stamps, skip)?);
        }
        let projects = list(&answer, "enabled").len();
        let total = chats.len();
        let mut sent = 0;
        let (mut batch, mut size) = (Vec::new(), 0);
        for chat in chats {
            progress(sent, total);
            let chat = chat.json();
            size += jv::out(&chat).len();
            batch.push(chat);
            if size >= BATCH {
                sent += batch.len();
                self.send(vec![("chats", Json::Array(std::mem::take(&mut batch)))])?;
                size = 0;
            }
        }
        if !batch.is_empty() {
            self.send(vec![("chats", Json::Array(batch))])?;
        }
        let named = std::fs::read_to_string(&self.full).unwrap_or_default();
        if !named.is_empty() {
            let held = answer
                .get("files")
                .ok_or("The server is too old for full chats. Update it, or run with --no-full.")?;
            let enabled: Vec<String> = list(&answer, "enabled")
                .iter()
                .filter(|e| text(e, "tool") == "claude" && named.lines().any(|n| n == text(e, "project")))
                .map(|e| text(e, "project").to_owned())
                .collect();
            upload::send(&self.history.claude.projects, &enabled, held, skip, |file| {
                self.send(vec![("file", file)]).map(|_| ())
            })?;
        }
        Ok((total, projects))
    }
}

fn computer_name() -> String {
    let said = |program: &str, args: &[&str]| {
        let out = std::process::Command::new(program).args(args).output().ok()?;
        let name = String::from_utf8_lossy(&out.stdout).trim().replace('/', "-");
        (!name.is_empty()).then_some(name)
    };
    said("scutil", &["--get", "ComputerName"])
        .or_else(|| said("hostname", &[]))
        .unwrap_or_else(|| "computer".into())
}

trait Wire: Read + Write {}
impl<T: Read + Write> Wire for T {}

/// The certificate an https:// server is checked against: the one named, else the one kept
/// from before, else where the app's "Get certificate" saves it. A copy is kept, so the
/// background program needs none of them again.
pub(super) fn authority(folder: &Path, home: &str, named: Option<&str>) -> Result<Arc<ClientConfig>, String> {
    let kept = folder.join("ca.pem");
    let downloaded = Path::new(home).join("Downloads/sarissio-ca.pem");
    let from = match named {
        Some(file) => PathBuf::from(file),
        // A newer download replaces the kept one: the server may have been set up again.
        None if downloaded.is_file() && newer(&downloaded, &kept) => downloaded,
        None => kept.clone(),
    };
    if !from.is_file() {
        return Err("No certificate for this server. In the app, open Settings, Network, press Get certificate, then try again (or give the file with --ca).".into());
    }
    let config = tls::client(&from).map_err(|e| format!("{}: {e}", from.display()))?;
    if from != kept {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        std::fs::copy(&from, &kept).map_err(|e| e.to_string())?;
    }
    Ok(config)
}

fn newer(file: &Path, than: &Path) -> bool {
    let changed = |f: &Path| std::fs::metadata(f).and_then(|m| m.modified()).ok();
    changed(file) > changed(than)
}

/// One call to the web app; returns what it answered.
pub(super) fn call(
    server: &str,
    tls: Option<&Arc<ClientConfig>>,
    key: &str,
    method: &str,
    path: &str,
    body: &str,
) -> Result<String, String> {
    let cannot = |e: std::io::Error| format!("Cannot reach {server}: {e}");
    let stream = TcpStream::connect(server).map_err(cannot)?;
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .map_err(cannot)?;
    stream
        .set_write_timeout(Some(Duration::from_secs(120)))
        .map_err(cannot)?;
    let mut stream: Box<dyn Wire> = match tls {
        None => Box::new(stream),
        Some(config) => {
            let host = server.rsplit_once(':').map_or(server, |(host, _)| host);
            let name = ServerName::try_from(host.trim_matches(['[', ']']).to_owned()).map_err(|e| e.to_string())?;
            let tls = ClientConnection::new(config.clone(), name).map_err(|e| e.to_string())?;
            Box::new(StreamOwned::new(tls, stream))
        }
    };
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: {server}\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .map_err(cannot)?;
    let mut reply = Vec::new();
    stream.take(512 << 20).read_to_end(&mut reply).map_err(cannot)?;
    let reply = String::from_utf8_lossy(&reply);
    let (head, body) = reply.split_once("\r\n\r\n").ok_or(format!("{server} did not answer"))?;
    match head.split_whitespace().nth(1) {
        Some("200") => Ok(body.to_owned()),
        Some("401") if path == "/api/agent" => {
            Err("The sync key is not right. Make a new one in the app, then run with --new-key.".into())
        }
        Some("401") => Err("The history key is not right. Make a new one in the app.".into()),
        _ => Err(format!("{server} said: {}", head.lines().next().unwrap_or(""))),
    }
}

/// The key from SARISSIO_KEY, the file it was saved to, or asked for once.
fn sync_key(folder: &std::path::Path, fresh: bool) -> Result<String, String> {
    if let Ok(key) = std::env::var("SARISSIO_KEY") {
        return Ok(key.trim().to_owned());
    }
    let file = folder.join("sync-key");
    if !fresh {
        if let Ok(key) = std::fs::read_to_string(&file) {
            return Ok(key.trim().to_owned());
        }
    }
    // A key piped in by the install command needs no asking.
    if std::io::stdin().is_terminal() {
        eprint!("Paste the sync key from the app and press Enter (it stays hidden): ");
    }
    let mut key = String::new();
    // Not shown while typed, so that it is not left on screen. Without a terminal `stty` does nothing.
    let echo = |how: &str| {
        std::process::Command::new("stty")
            .arg(how)
            .stderr(std::process::Stdio::null())
            .status()
    };
    let _ = echo("-echo");
    let read = std::io::stdin().read_line(&mut key);
    let _ = echo("echo");
    eprintln!();
    read.map_err(|e| e.to_string())?;
    let key = key.trim().to_owned();
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("That is not a sync key.".into());
    }
    save_key(folder, &key)?;
    Ok(key)
}

/// Kept in a file only its owner can read.
fn save_key(folder: &std::path::Path, key: &str) -> Result<(), String> {
    let file = folder.join("sync-key");
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&file);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)
        .and_then(|mut f| writeln!(f, "{key}"))
        .map_err(|e| e.to_string())
}

/// Claude Code's name for a folder's chats.
fn project(folder: &str) -> Result<String, String> {
    let folder = std::fs::canonicalize(folder).map_err(|e| format!("{folder}: {e}"))?;
    let folder = folder.to_str().ok_or("that folder's name is not text")?;
    Ok(folder
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect())
}

/// `sarissio sync --server http[s]://host:port [--ca FILE] [--new-key] [--once | --install]`, or
/// `sarissio sync --status | --uninstall`; how often is set in the app.
pub fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("--status") if args.len() == 1 => return service::status(),
        Some("--uninstall") if args.len() == 1 => return service::uninstall(),
        _ => {}
    }
    let (mut server, mut fresh, mut once, mut install) = (String::new(), false, false, false);
    let mut json = false;
    let mut ca = None;
    let (mut full, mut no_full) = (Vec::new(), false);
    let mut args = args.iter().peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--server" => server = args.next().cloned().ok_or("--server needs a value")?,
            "--new-key" => fresh = true,
            "--ca" => ca = Some(args.next().cloned().ok_or("--ca needs a value")?),
            "--once" => once = true,
            // A project's folder, or this one.
            "--full" => {
                let folder = args.next_if(|a| !a.starts_with("--"));
                full.push(project(folder.map_or(".", String::as_str))?);
            }
            "--no-full" => no_full = true,
            "--install" => install = true,
            // For the menu bar app, which also ends this program by closing its input.
            "--json" => json = true,
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    let secure = server.starts_with("https://");
    let server = server
        .strip_prefix(if secure { "https://" } else { "http://" })
        .unwrap_or(&server)
        .trim_end_matches('/')
        .to_owned();
    // Only what an address is made of: it is written into service files.
    let plain = server.chars().all(|c| c.is_alphanumeric() || ".-_:[]".contains(c));
    if server.is_empty() || !plain {
        return Err("--server http://address:port or https://address:port is required".into());
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let mut history = History::from_env();
    // Its own copy to send from, apart from the index the search tool uses.
    history.claude.db = PathBuf::from(&home).join(".local/share/sarissio/outbox.db");
    let folder = std::path::Path::new(&home).join(".local/share/sarissio");
    let tls = match secure {
        true => Some(authority(&folder, &home, ca.as_deref())?),
        false => None,
    };
    // Kept as a file, so the background program follows it too.
    let marker = folder.join("sync-full");
    if no_full {
        let _ = std::fs::remove_file(&marker);
    }
    if !full.is_empty() {
        let mut named: Vec<String> = std::fs::read_to_string(&marker)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        named.append(&mut full);
        named.sort();
        named.dedup();
        std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(&marker, named.join("\n")))
            .map_err(|e| e.to_string())?;
        eprintln!(
            "Whole chats are sent for these, when switched on in the app:\n  {}",
            named.join("\n  ")
        );
    }
    let key = sync_key(&folder, fresh)?;
    let agent = Agent {
        server,
        tls,
        key,
        computer: computer_name(),
        history,
        full: marker,
    };
    if install {
        // The background program reads the key from its file, and has nobody to tell of a wrong one.
        agent.send(Vec::new())?;
        save_key(&folder, &agent.key)?;
        let scheme = if secure { "https" } else { "http" };
        return service::install(&format!("{scheme}://{}", agent.server));
    }
    if json {
        std::thread::spawn(|| {
            let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
            std::process::exit(0);
        });
    }
    let mut screen = Screen::new(json);
    let (mut greeted, mut projects) = (false, 0);
    // The last full sync: when, and at which "sync now".
    let mut done: Option<(std::time::Instant, i64)> = None;
    loop {
        let outcome = agent.send(Vec::new()).and_then(|plan| {
            let (interval, run) = (number(&plan, "interval"), number(&plan, "run"));
            if !once && !greeted {
                screen.header(&agent.server, interval);
                greeted = true;
            }
            let due =
                done.is_none_or(|(at, ran)| ran != run || (interval > 0 && at.elapsed().as_secs() >= interval as u64));
            if !due {
                return Ok(None);
            }
            screen.worked(projects);
            let since = std::time::Instant::now();
            let round = agent.round(|sent, total| screen.progress(sent, total, since))?;
            done = Some((std::time::Instant::now(), run));
            Ok(Some(round))
        });
        match outcome {
            Ok(Some((sent, _))) if once => println!("Sent {}.", counted(sent)),
            Ok(Some((sent, enabled))) => {
                projects = enabled;
                screen.sent(sent, projects);
            }
            Ok(None) => screen.worked(projects),
            Err(e) => {
                let _ = agent.send(vec![("error", jv::s(e.clone()))]);
                if once {
                    return Err(e);
                }
                screen.failed(&e);
            }
        }
        if once {
            return Ok(());
        }
        std::thread::sleep(CHECK);
    }
}
