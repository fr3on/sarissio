//! The command line: `serve`, `app`, `sync-admin` and `reset-account`.

use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use sarissio_common::install::HELPER;

use super::pool::pool;
use super::routes::history_key;
use super::server::listen;
use super::{App, NAME};
use crate::auth::{random_hex, Auth};
use crate::history::History;
use crate::jv::{self, Json};
use crate::studio::Remote;
use crate::sync;

/// `sarissio sync-admin ACTION`, on the server: for the app on your computer, over SSH.
pub fn sync_admin(args: &[String]) -> Result<(), String> {
    let mut input = String::new();
    std::io::stdin()
        .take(super::server::MAX_BODY as u64)
        .read_to_string(&mut input)
        .map_err(|e| e.to_string())?;
    let body = Json::parse(&input).ok_or("bad message")?;
    let history = History::from_env();
    let store = &history.claude;
    let answer = match args.first().map(String::as_str) {
        Some(action @ ("map" | "search" | "read" | "asks" | "turn")) => pool(&history, action, &body),
        Some("sync") => sync::overview(store),
        Some("sync-set") => sync::choose(store, &body),
        Some("sync-options") => sync::options(store, &body),
        Some("sync-key") => Auth::new(data_folder())?
            .new_sync_key()
            .map(|key| jv::obj([("key", jv::s(key))])),
        Some("history-key") => history_key(&Auth::new(data_folder())?, &body),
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
    std::thread::spawn(save_catalog);
    listen(app, &address)
}

/// Saves the model lists on the server every hour, so that they show without a network.
fn save_catalog() {
    let server = Remote::here();
    std::thread::sleep(Duration::from_secs(120));
    loop {
        // What could not be fetched keeps what was saved before, so a failure needs nothing.
        // A slow network gets longer than a page's question does: it asks about every model.
        let _ = server.run(
            &format!("{HELPER} hub"),
            r#"{"do":"sync"}"#.into(),
            Duration::from_secs(600),
        );
        std::thread::sleep(Duration::from_secs(3600));
    }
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
