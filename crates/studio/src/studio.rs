//! Manage the server: over SSH from another computer, directly when running on it.
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::jv::{self, Json};

use sarissio_common::install::HELPER;
const ACTIONS: [&str; 14] = [
    "status", "control", "boot", "apply", "logs", "config", "history", "key", "update", "hub", "hardware", "token",
    "keys", "engines",
];

pub struct Remote {
    command: Vec<String>,
    /// Empty when the app runs on the server itself.
    host: String,
}

impl Remote {
    pub fn here() -> Remote {
        Remote {
            command: Vec::new(),
            host: String::new(),
        }
    }

    /// Run a fixed command on the server with `input` on its stdin; its output.
    pub fn run(&self, line: &str, input: String, limit: Duration) -> Result<String, String> {
        let mut command;
        if self.host.is_empty() {
            let home = std::env::var("HOME").unwrap_or_default();
            let (program, rest) = line.split_once(' ').unwrap_or((line, ""));
            command = Command::new(format!("{home}/{program}"));
            command.args(rest.split_whitespace());
        } else {
            command = Command::new("ssh");
            command.args(&self.command).arg(&self.host).arg(line);
        }
        match run(command, input, limit)? {
            (true, out, _) => Ok(out),
            (false, _, err) => Err(format!(
                "Cannot reach the server: {}",
                err.trim().lines().last().unwrap_or("it failed")
            )),
        }
    }

    pub fn new(host: &str, key: &str) -> Result<Remote, String> {
        if host.starts_with('-') {
            return Err("bad host".into());
        }
        let home = std::env::var("HOME").unwrap_or_default();
        // One connection, reused, so that polling stays cheap.
        let control = format!("ControlPath={home}/.ssh/sarissio-%C");
        let mut command: Vec<String> = [
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=6",
            "-o",
            "ControlMaster=auto",
            "-o",
            &control,
            "-o",
            "ControlPersist=60",
        ]
        .map(String::from)
        .into();
        if !key.is_empty() {
            let key = key
                .strip_prefix("~/")
                .map_or_else(|| key.into(), |rest| format!("{home}/{rest}"));
            command.extend(["-i".into(), key]);
        }
        Ok(Remote {
            command,
            host: host.into(),
        })
    }

    pub fn call(&self, action: &str, args: Option<&Json>) -> Json {
        // Only the fixed action name reaches the remote shell; values travel on stdin.
        if !ACTIONS.contains(&action) {
            return jv::error("unknown action");
        }
        let input = args
            .filter(|a| jv::truthy(Some(a)))
            .map_or_else(|| "{}".into(), jv::out);
        let limit = Duration::from_secs(match action {
            // Cutting an apply short would leave it half done: longer than its own waits.
            "apply" | "engines" => 3600,
            "update" | "hub" => 60, // both ask another machine, which can be slow
            _ => 30,
        });
        match self.run(&format!("{HELPER} {action}"), input, limit) {
            Ok(out) => Json::parse(&out).unwrap_or_else(|| jv::error("Cannot reach the server: bad answer")),
            Err(e) => jv::error(e),
        }
    }
}

/// Run with `input` on stdin; (succeeded, stdout, stderr). Killed after `limit`.
fn run(mut command: Command, input: String, limit: Duration) -> Result<(bool, String, String), String> {
    let cannot = |e: std::io::Error| format!("Cannot reach the server: {e}");
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(cannot)?;
    let mut stdin = child.stdin.take().expect("piped");
    std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    fn drain(mut pipe: impl Read + Send + 'static) -> mpsc::Receiver<String> {
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            let _ = send.send(String::from_utf8_lossy(&bytes).into_owned());
        });
        receive
    }
    let out = drain(child.stdout.take().expect("piped"));
    let err = drain(child.stderr.take().expect("piped"));
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().map_err(cannot)? {
            let read = |pipe: mpsc::Receiver<String>| pipe.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
            return Ok((status.success(), read(out), read(err)));
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The server did not answer in time.".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
