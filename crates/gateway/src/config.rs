//! Command-line settings.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sarissio_common::named;

use crate::rewrite::Options;

pub const USAGE: &str = "\
sarissio-gateway --upstream HOST:PORT [options]
  --listen HOST:PORT   where clients connect (127.0.0.1:25601)
  --name HOST          a domain this server is also reached by (repeatable)
  --control PATH       sarissio-control, to load the model a request names
  --context TOKENS     the model's context size (262144)
  --threshold SHARE    prune when the context passes this share (0.6)
  --hints              add a line of advice under errors agents often repeat
  --knowledge DIR      tell an agent what is known about the project it works in
  --hold               keep risky shell commands and secret files from the agent
  --review             have the writing model look again at doubted commands
  --no-pin-effort      pass reasoning_effort through unchanged
  --key-file PATH      require the password in this file
  --timeout SECONDS    drop a client that stops taking the answer (120)
  --history FOLDER     keep a database of requests, speeds and events there
The status page is at /status.";

/// What protects the gateway from clients that misbehave.
#[derive(Clone, Copy)]
pub struct Limits {
    /// Requests served at once; more wait their turn.
    pub connections: usize,
    /// How long one waits for its turn before being turned away.
    pub wait: Duration,
    /// How long a client may pause while sending its request.
    pub read: Duration,
    /// How long a client may stop taking the answer.
    pub write: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            // Half is one address's share: room for 64 agents from one machine, and the app.
            connections: 192,
            wait: Duration::from_secs(60),
            read: Duration::from_secs(30),
            write: Duration::from_secs(120),
        }
    }
}

pub struct Config {
    pub listen: String,
    pub upstream: String,
    /// The control helper, used to load the model a request names. Off without it.
    pub control: Option<String>,
    pub options: Options,
    pub limits: Limits,
    /// The password clients must send, if any.
    pub key: Option<String>,
    pub names: Vec<String>,
    /// Where the keys of persons and devices are, beside the password's file.
    pub named: Option<PathBuf>,
    /// Where the history is kept, if at all.
    pub history: Option<PathBuf>,
    /// Where each shared project's knowledge is, to tell agents. Off without it.
    pub knowledge: Option<PathBuf>,
    /// Keep risky tool calls from the agent, not only mark them.
    pub hold: bool,
    /// Have the writing model look again at what the decision model doubts.
    pub review: bool,
    /// Where a certificate for HTTPS is looked for; none, and only plain HTTP is spoken.
    pub tls: Option<PathBuf>,
}

impl Config {
    pub fn new(upstream: impl Into<String>) -> Self {
        Self {
            listen: "127.0.0.1:25601".into(),
            upstream: upstream.into(),
            control: None,
            options: Options {
                context: 262_144,
                threshold: 0.6,
                pin_effort: true,
                hints: false,
            },
            limits: Limits::default(),
            key: None,
            names: Vec::new(),
            named: None,
            history: None,
            knowledge: None,
            hold: false,
            review: false,
            tls: None,
        }
    }

    pub fn from_args(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut config = Self::new("");
        config.tls = Some(sarissio_common::tls::folder());
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or(format!("{arg} needs a value"));
            match arg.as_str() {
                "--listen" => config.listen = value()?,
                "--name" => config.names.push(value()?),
                "--upstream" => config.upstream = value()?,
                "--context" => {
                    config.options.context = value()?
                        .parse()
                        .ok()
                        .filter(|&n| n > 0)
                        .ok_or("--context needs a whole number above 0")?;
                }
                "--threshold" => {
                    config.options.threshold = value()?
                        .parse()
                        .ok()
                        .filter(|&t| t > 0.0 && t <= 1.0)
                        .ok_or("--threshold needs a number above 0, up to 1")?;
                }
                "--hints" => config.options.hints = true,
                "--knowledge" => config.knowledge = Some(value()?.into()),
                "--hold" => config.hold = true,
                "--review" => config.review = true,
                "--no-pin-effort" => config.options.pin_effort = false,
                "--timeout" => {
                    let seconds = value()?
                        .parse()
                        .ok()
                        .filter(|&s| s > 0)
                        .ok_or("--timeout needs a whole number of seconds")?;
                    config.limits.write = Duration::from_secs(seconds);
                }
                "--control" => config.control = Some(value()?),
                "--history" => config.history = Some(value()?.into()),
                "--key-file" => {
                    let path = PathBuf::from(value()?);
                    config.key = Some(read_key(&path)?);
                    config.named = Some(named::beside(&path));
                }
                _ => return Err(format!("unknown argument {arg}")),
            }
        }
        if config.upstream.is_empty() {
            return Err("--upstream HOST:PORT is required".into());
        }
        Ok(config)
    }
}

fn read_key(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let key = text.trim();
    if key.is_empty() {
        return Err(format!("{} is empty", path.display()));
    }
    Ok(key.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Config, String> {
        Config::from_args(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn settings_are_checked() {
        assert_eq!(parse("--upstream a:1").unwrap().upstream, "a:1");
        for bad in [
            "",
            "--upstream",
            "--upstream a:1 --context 0",
            "--upstream a:1 --threshold 2",
            "--upstream a:1 --threshold nan",
            "--upstream a:1 --key-file /no/such/file",
            "--upstream a:1 --wat",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
