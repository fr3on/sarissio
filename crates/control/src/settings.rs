//! The settings: reading them, checking a change, writing it.

use std::net::{SocketAddr, TcpListener};

use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj, s};

use crate::engine::models;
use crate::keys::{key_file, key_in_use, make_key};
use crate::paths::Paths;
use crate::system::{put, read};
use crate::Result;

/// Gateway and engine values used when the settings file does not say.
const TIMEOUT: i64 = 120;
const KEEPALIVE: i64 = 10;
const CONTEXTS: [i64; 4] = [65536, 131072, 262144, 524288]; // a model trained on less uses its own limit

pub fn environment(paths: &Paths) -> Result<Vec<(String, String)>> {
    let text = read(&paths.env)?;
    Ok(text
        .lines()
        .filter_map(|l| l.trim().split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect())
}

/// The single word after `key:` on a line of its own.
pub fn yaml_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let value = line.trim_start().strip_prefix(key)?.strip_prefix(':')?.trim();
        (!value.is_empty() && !value.contains(char::is_whitespace)).then_some(value)
    })
}

#[derive(Clone, PartialEq)]
pub struct Settings {
    pub seqs: i64,
    pub context: i64,
    pub headroom: i64,
    pub model: String,
    pub threshold: f64,
    pub listen: String,
    pub timeout: i64,
    pub keepalive: i64,
    pub auth: bool,
}

impl Settings {
    pub fn json(&self) -> Json {
        obj([
            ("seqs", n(self.seqs)),
            ("context", n(self.context)),
            ("headroom", n(self.headroom)),
            ("model", s(self.model.clone())),
            ("threshold", n(self.threshold)),
            ("listen", s(self.listen.clone())),
            ("timeout", n(self.timeout)),
            ("keepalive", n(self.keepalive)),
            ("auth", Json::Bool(self.auth)),
        ])
    }
}

pub fn settings(paths: &Paths) -> Result<Settings> {
    let text = read(&paths.yaml)?;
    let value = |key: &str| yaml_value(&text, key).ok_or(format!("cannot find {key} in the settings file"));
    let int = |key: &str| value(key)?.parse().map_err(|_| format!("{key} is not a number"));
    let model = value("model")?;
    let env = environment(paths)?;
    let field = |name: &str| env.iter().find(|f| f.0 == name).map(|f| f.1.as_str());
    let threshold = field("THRESHOLD");
    let extra: Vec<&str> = field("GATEWAY_EXTRA").unwrap_or("").split_whitespace().collect();
    let timeout = extra
        .windows(2)
        .find(|w| w[0] == "--timeout")
        .and_then(|w| w[1].parse().ok());
    let keepalive = yaml_value(&text, "keepalive").and_then(|v| v.trim_end_matches('s').parse().ok());
    Ok(Settings {
        listen: field("LISTEN").unwrap_or("").to_owned(),
        timeout: timeout.unwrap_or(TIMEOUT),
        keepalive: keepalive.unwrap_or(KEEPALIVE),
        auth: extra.contains(&"--key-file"),
        seqs: int("max-num-seqs")?,
        context: int("max-model-len")?,
        headroom: int("gpu-headroom-mib")?,
        model: model.rsplit('/').next().unwrap_or(model).to_owned(),
        threshold: threshold.map_or(Ok(0.6), |f| {
            f.parse().map_err(|_| "THRESHOLD is not a number".to_owned())
        })?,
    })
}

/// The settings asked for, if every one is allowed.
pub fn checked(paths: &Paths, old: &Settings, new: &Json) -> Result<Settings> {
    let mut value = old.clone();
    let int = |key: &str, keep: i64, message: &str| match new.get(key) {
        None => Ok(keep),
        Some(Json::Number(n)) => n.parse::<i64>().map_err(|_| message.to_owned()),
        Some(_) => Err(message.to_owned()),
    };
    value.seqs = int("seqs", old.seqs, "agents at once: 1 to 16")?;
    if !(1..=16).contains(&value.seqs) {
        return Err("agents at once: 1 to 16".into());
    }
    let contexts = format!("context: {}", CONTEXTS.map(|c| c.to_string()).join(", "));
    value.context = int("context", old.context, &contexts)?;
    if !CONTEXTS.contains(&value.context) {
        return Err(contexts);
    }
    value.headroom = int("headroom", old.headroom, "memory headroom: 96 to 4096 MiB")?;
    if !(96..=4096).contains(&value.headroom) {
        return Err("memory headroom: 96 to 4096 MiB".into());
    }
    value.threshold = match new.get("threshold") {
        None => old.threshold,
        Some(Json::Number(n)) => n.parse().map_err(|_| "cleanup threshold: 0.2 to 1")?,
        Some(_) => return Err("cleanup threshold: 0.2 to 1".into()),
    };
    if !(0.2..=1.0).contains(&value.threshold) {
        return Err("cleanup threshold: 0.2 to 1".into());
    }
    if let Some(model) = new.get("model") {
        value.model = model.as_str().ok_or("no such model file")?.to_owned();
    }
    if !models(paths).iter().any(|m| m.0 == value.model) {
        return Err("no such model file".into());
    }
    let timeouts = "stalled client timeout: 30 to 900 seconds";
    value.timeout = int("timeout", old.timeout, timeouts)?;
    if value.timeout != old.timeout && !(30..=900).contains(&value.timeout) {
        return Err(timeouts.into());
    }
    let beats = "heartbeat: 1 to 60 seconds";
    value.keepalive = int("keepalive", old.keepalive, beats)?;
    if !(1..=60).contains(&value.keepalive) {
        return Err(beats.into());
    }
    match new.get("auth") {
        None => {}
        Some(Json::Bool(on)) => value.auth = *on,
        Some(_) => return Err("API key: on or off".into()),
    }
    if let Some(listen) = new.get("listen") {
        value.listen = listen.as_str().unwrap_or("").trim().to_owned();
        if value.listen != old.listen {
            let address: SocketAddr = value.listen.parse().map_err(|_| "listen address: address:port")?;
            if address.ip().is_unspecified() {
                return Err("listen address: name one address of this machine".into());
            }
            if address.port() < 1024 || [25603, 25600].contains(&address.port()) {
                return Err("listen address: a port from 1024, not the engine's or this app's".into());
            }
            TcpListener::bind((address.ip(), 0)).map_err(|_| "listen address: not an address of this machine")?;
        }
    }
    Ok(value)
}

/// Put `new` after `key:`, on the one line that has it.
pub fn replace_value(text: &str, key: &str, new: &str) -> Result<String> {
    let mut count = 0;
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let after = line.trim_start().strip_prefix(key).and_then(|r| r.strip_prefix(':'));
            match after {
                Some(after) if after.starts_with([' ', '\t']) && yaml_value(line, key).is_some() => {
                    count += 1;
                    let gap = after.len() - after.trim_start().len();
                    format!("{}{new}", &line[..line.len() - after.len() + gap])
                }
                _ => line.to_owned(),
            }
        })
        .collect();
    if count != 1 {
        return Err(format!("cannot find {key} in the settings file"));
    }
    Ok(lines.join("\n"))
}

pub fn write(paths: &Paths, value: &Settings) -> Result<()> {
    let mut text = read(&paths.yaml)?;
    let model = paths.engine_dir.join(&value.model).display().to_string();
    for (key, new) in [
        ("max-num-seqs", value.seqs.to_string()),
        ("max-model-len", value.context.to_string()),
        ("gpu-headroom-mib", value.headroom.to_string()),
        ("model", model),
    ] {
        text = replace_value(&text, key, &new)?;
    }
    // The engine's own default is left unwritten until it is changed.
    if yaml_value(&text, "keepalive").is_some() {
        text = replace_value(&text, "keepalive", &format!("{}s", value.keepalive))?;
    } else if value.keepalive != KEEPALIVE {
        let line = format!("  keepalive: {}s\n", value.keepalive);
        match text.find("scheduler:\n") {
            Some(at) => text.insert_str(at + "scheduler:\n".len(), &line),
            None => text = format!("{}\nscheduler:\n{line}", text.trim_end_matches('\n')),
        }
    }
    let mut values = environment(paths)?;
    // Options added to the gateway by hand stay; only the two the app sets are replaced.
    let mut others = values
        .iter()
        .find(|f| f.0 == "GATEWAY_EXTRA")
        .map_or("", |f| &f.1)
        .split_whitespace();
    let mut extra = format!("--timeout {}", value.timeout);
    if value.auth {
        let key = key_in_use(paths);
        if key == key_file(paths) {
            make_key(paths)?;
        }
        extra += &format!(" --key-file {}", key.display());
    }
    while let Some(word) = others.next() {
        if word == "--timeout" || word == "--key-file" {
            others.next();
        } else {
            extra += &format!(" {word}");
        }
    }
    for (key, new) in [
        ("LISTEN", value.listen.clone()),
        ("CONTEXT", value.context.to_string()),
        ("THRESHOLD", value.threshold.to_string()),
        ("GATEWAY_EXTRA", extra),
    ] {
        match values.iter_mut().find(|f| f.0 == key) {
            Some(field) => field.1 = new,
            None => values.push((key.into(), new)),
        }
    }
    put(&paths.yaml, &text)?;
    put(
        &paths.env,
        &values.iter().map(|(k, v)| format!("{k}={v}\n")).collect::<String>(),
    )
}
