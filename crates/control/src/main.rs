//! Run on the server, by the desktop app over SSH: state, start/stop, settings, logs.
//!
//! usage: agent-studio ACTION   (arguments as JSON on stdin; the answer is JSON on stdout)
//! Only the actions and values listed here are possible.
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use std::{env, fs};

use sarissio_common::json::Json;
use sarissio_common::sqlite::Value;
use sarissio_common::{gpu, history};

const UNITS: [(&str, &str); 2] = [("engine", "agent-radiance"), ("proxy", "agent-proxy")];
const ENGINE_UNIT: &str = UNITS[0].1;
const PROXY_UNIT: &str = UNITS[1].1;
/// Gateway and engine values used when the settings file does not say.
const TIMEOUT: i64 = 120;
const KEEPALIVE: i64 = 10;
const CONTEXTS: [i64; 3] = [65536, 131072, 262144]; // the model was converted for at most the last
/// (file, what it reads, the checkpoint it was converted from)
const MODELS: [(&str, &str, &str); 2] = [
    ("qwen4-vis.rad", "reads images", "Q4_K_M GGUF"),
    ("qwen4-gguf.rad", "no images", "Q4_K_M GGUF"),
];

type Result<T> = std::result::Result<T, String>;

struct Paths {
    engine_dir: PathBuf,
    yaml: PathBuf,
    env: PathBuf,
    history: PathBuf,
    engine: String, // address of the model server, on this machine only
}

impl Paths {
    fn new() -> Paths {
        let home = PathBuf::from(env::var("HOME").unwrap_or_default());
        let engine_dir = home.join("engine_trials");
        Paths {
            yaml: home.join(".config/sarissio/sarissio-engine.yaml"),
            env: home.join(".config/sarissio/sarissio-gateway.env"),
            history: home.join(".local/share/sarissio/history"), // outside the synced source
            engine_dir,
            engine: env::var("STUDIO_ENGINE").unwrap_or_else(|_| "127.0.0.1:25603".into()),
        }
    }
}

fn s(value: impl Into<String>) -> Json {
    Json::String(value.into())
}

fn n(value: impl std::fmt::Display) -> Json {
    Json::Number(value.to_string())
}

fn obj<const N: usize>(fields: [(&str, Json); N]) -> Json {
    Json::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn run(program: &str, args: &[&str]) -> Result<String> {
    let done = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    Ok(String::from_utf8_lossy(&done.stdout).into_owned())
}

fn systemctl(args: &[&str]) -> Result<String> {
    run("systemctl", &[&["--user"], args].concat())
}

/// A small HTTP/1.0 call (so the answer is never chunked); the JSON body of a 2xx reply.
fn fetch(address: &str, path: &str, body: Option<&str>, limit: Duration) -> Option<Json> {
    fetch_as(address, path, body, limit, "")
}

fn fetch_as(address: &str, path: &str, body: Option<&str>, limit: Duration, key: &str) -> Option<Json> {
    let auth = if key.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {key}\r\n")
    };
    let socket = address.parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&socket, Duration::from_secs(3)).ok()?;
    stream.set_read_timeout(Some(limit)).ok()?;
    let request = match body {
        Some(body) => format!(
            "POST {path} HTTP/1.0\r\nHost: {address}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ),
        None => format!("GET {path} HTTP/1.0\r\nHost: {address}\r\n{auth}\r\n"),
    };
    stream.write_all(request.as_bytes()).ok()?;
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).ok()?;
    let reply = String::from_utf8_lossy(&reply);
    let (head, body) = reply.split_once("\r\n\r\n")?;
    head.split_whitespace()
        .nth(1)?
        .starts_with('2')
        .then(|| Json::parse(body))?
}

struct Service {
    state: String,
    boot: bool,
    since: String,
    restarts: String,
}

fn service(unit: &str) -> Result<Service> {
    let shown = systemctl(&[
        "show",
        unit,
        "-p",
        "ActiveState,SubState,UnitFileState,ActiveEnterTimestamp,NRestarts",
    ])?;
    let field = |name: &str| {
        shown
            .lines()
            .filter_map(|l| l.split_once('='))
            .find(|f| f.0 == name)
            .map(|f| f.1.to_owned())
    };
    Ok(Service {
        state: field("ActiveState").unwrap_or_else(|| "unknown".into()),
        boot: field("UnitFileState").as_deref() == Some("enabled"),
        since: field("ActiveEnterTimestamp").unwrap_or_default(),
        restarts: field("NRestarts").unwrap_or_else(|| "0".into()),
    })
}

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn environment(paths: &Paths) -> Result<Vec<(String, String)>> {
    let text = read(&paths.env)?;
    Ok(text
        .lines()
        .filter_map(|l| l.trim().split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect())
}

/// The single word after `key:` on a line of its own.
fn yaml_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let value = line.trim_start().strip_prefix(key)?.strip_prefix(':')?.trim();
        (!value.is_empty() && !value.contains(char::is_whitespace)).then_some(value)
    })
}

#[derive(Clone, PartialEq)]
struct Settings {
    seqs: i64,
    context: i64,
    headroom: i64,
    model: String,
    threshold: f64,
    listen: String,
    timeout: i64,
    keepalive: i64,
    auth: bool,
}

impl Settings {
    fn json(&self) -> Json {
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

fn settings(paths: &Paths) -> Result<Settings> {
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

fn engine_stats(paths: &Paths) -> Option<Json> {
    let stats = fetch(&paths.engine, "/stats", None, Duration::from_secs(3))?;
    let keys = [
        "running",
        "waiting",
        "kv_tokens_used",
        "kv_tokens_total",
        "prefix_hit_rate",
        "decode_tps",
        "prefill_tps",
        "total_requests",
        "max_num_seqs",
        "preemptions",
        "uptime_s",
        "version",
    ];
    Some(Json::Object(
        keys.iter()
            .map(|k| (k.to_string(), stats.get(k).cloned().unwrap_or(Json::Null)))
            .collect(),
    ))
}

/// The model files, by name.
fn models(paths: &Paths) -> Vec<(String, u64)> {
    let mut found: Vec<(String, u64)> = fs::read_dir(&paths.engine_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, fs::metadata(e.path()).ok()?.len())))
        .filter(|(name, _)| name.ends_with(".rad") && !name.starts_with('.'))
        .collect();
    found.sort();
    found
}

/// Bytes on the disk that holds the models.
fn disk(folder: &Path) -> Json {
    let shown = run("df", &["-B1", "--output=size,avail", &folder.display().to_string()]).unwrap_or_default();
    let numbers: Vec<u64> = shown.split_whitespace().filter_map(|w| w.parse().ok()).collect();
    match numbers[..] {
        [total, free] => obj([("total", n(total)), ("free", n(free))]),
        _ => Json::Null,
    }
}

fn key_file(paths: &Paths) -> PathBuf {
    paths.env.with_file_name("api-key")
}

/// The API key, made the first time it is needed; only this user can read it.
fn make_key(paths: &Paths) -> Result<()> {
    if fs::read_to_string(key_file(paths)).is_ok_and(|k| !k.trim().is_empty()) {
        return Ok(());
    }
    let mut random = [0u8; 24];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut random))
        .map_err(|e| format!("no random numbers: {e}"))?;
    let key: String = random.iter().map(|b| format!("{b:02x}")).collect();
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(key_file(paths))
        .and_then(|mut f| writeln!(f, "sr-{key}"))
        .map_err(|e| format!("API key: {e}"))
}

/// Shown only when asked for, never with the status or the settings files.
fn key(paths: &Paths) -> Result<Json> {
    if !settings(paths)?.auth {
        return Err("The API key is off.".into());
    }
    Ok(obj([("key", s(read(&key_file(paths))?.trim()))]))
}

fn gateway_status(paths: &Paths, value: &Settings) -> Option<Json> {
    let key = if value.auth {
        fs::read_to_string(key_file(paths)).unwrap_or_default()
    } else {
        String::new()
    };
    fetch_as(&value.listen, "/status.json", None, Duration::from_secs(3), key.trim())
}

fn status(paths: &Paths) -> Result<Json> {
    let value = settings(paths)?;
    let proxy = gateway_status(paths, &value);
    let models = models(paths).into_iter().map(|(file, bytes)| {
        let (note, from) = MODELS.iter().find(|m| m.0 == file).map_or(("", ""), |m| (m.1, m.2));
        let path = paths.engine_dir.join(&file);
        let modified = fs::metadata(&path).and_then(|m| m.modified()).ok();
        let modified = modified
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        obj([
            ("file", s(file)),
            ("bytes", n(bytes)),
            ("note", s(note)),
            ("from", s(from)),
            ("path", s(path.display().to_string())),
            ("modified", n(modified)),
        ])
    });
    let mut services = Vec::new();
    for (name, unit) in UNITS {
        let v = service(unit)?;
        let json = obj([
            ("state", s(v.state)),
            ("boot", Json::Bool(v.boot)),
            ("since", s(v.since)),
            ("restarts", s(v.restarts)),
        ]);
        services.push((name.to_owned(), json));
    }
    Ok(obj([
        ("gpu", gpu::read()),
        ("engine", engine_stats(paths).unwrap_or(Json::Null)),
        ("proxy", proxy.unwrap_or(Json::Null)),
        ("settings", value.json()),
        ("models", Json::Array(models.collect())),
        ("disk", disk(&paths.engine_dir)),
        ("versions", obj([("proxy", s(env!("CARGO_PKG_VERSION")))])),
        ("services", Json::Object(services)),
        ("address", s(value.listen.clone())),
        ("password", Json::Bool(value.auth)),
    ]))
}

/// Requests the model server is answering now.
fn busy(paths: &Paths) -> i64 {
    let running = engine_stats(paths).and_then(|v| match v.get("running") {
        Some(Json::Number(n)) => n.parse::<f64>().ok(),
        _ => None,
    });
    running.unwrap_or(0.0) as i64
}

fn unit(args: &Json) -> Result<&'static str> {
    let name = args.get("service").and_then(Json::as_str).unwrap_or("");
    UNITS
        .iter()
        .find(|u| u.0 == name)
        .map(|u| u.1)
        .ok_or("unknown service".into())
}

/// Start, stop or restart one service; refuses to cut requests unless forced.
fn control(paths: &Paths, args: &Json) -> Result<Json> {
    let unit = unit(args)?;
    let verb = args.get("verb").and_then(Json::as_str).unwrap_or("");
    if !["start", "stop", "restart"].contains(&verb) {
        return Err("unknown action".into());
    }
    if verb != "start" && args.get("force") != Some(&Json::Bool(true)) && busy(paths) > 0 {
        return Ok(obj([("busy", n(busy(paths)))]));
    }
    if apply_lock(paths)?.try_lock().is_err() {
        return Err("Settings are being applied. Wait for that to finish.".into());
    }
    systemctl(&["--no-block", verb, unit])?;
    Ok(obj([]))
}

fn boot(args: &Json) -> Result<Json> {
    let verb = if args.get("on") == Some(&Json::Bool(true)) {
        "enable"
    } else {
        "disable"
    };
    systemctl(&[verb, ENGINE_UNIT, PROXY_UNIT])?;
    Ok(obj([]))
}

/// The engine is up and answers a real question.
fn wait_for_engine(paths: &Paths) -> Result<bool> {
    let deadline = Instant::now() + Duration::from_secs(240);
    let restarts = service(ENGINE_UNIT)?.restarts; // any change from here is a crash
    while Instant::now() < deadline {
        if engine_stats(paths).is_some() {
            let body = r#"{"model":"qwen4","max_tokens":300,"reasoning_effort":"low","messages":[{"role":"user","content":"Reply with the word ready."}]}"#;
            let reply = fetch(
                &paths.engine,
                "/v1/chat/completions",
                Some(body),
                Duration::from_secs(120),
            );
            let said = reply.as_ref().and_then(|r| match r.get("choices") {
                Some(Json::Array(c)) => c.first()?.get("message")?.get("content")?.as_str(),
                _ => None,
            });
            return Ok(said.unwrap_or("").to_lowercase().contains("ready"));
        }
        let now = service(ENGINE_UNIT)?;
        if now.state == "failed" || now.restarts != restarts {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_secs(3));
    }
    Ok(false)
}

/// The settings asked for, if every one is allowed.
fn checked(paths: &Paths, old: &Settings, new: &Json) -> Result<Settings> {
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
fn replace_value(text: &str, key: &str, new: &str) -> Result<String> {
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

/// Write a whole file or leave the old one.
fn put(path: &Path, content: &str) -> Result<()> {
    let new = PathBuf::from(format!("{}.new", path.display()));
    fs::write(&new, content)
        .and_then(|()| fs::rename(&new, path))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn write(paths: &Paths, value: &Settings) -> Result<()> {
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
    let mut extra = format!("--timeout {}", value.timeout);
    if value.auth {
        make_key(paths)?;
        extra += &format!(" --key-file {}", key_file(paths).display());
    }
    let mut values = environment(paths)?;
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

fn previous(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.previous", path.display()))
}

fn restart_engine() -> Result<()> {
    systemctl(&["reset-failed", ENGINE_UNIT])?;
    systemctl(&["restart", ENGINE_UNIT])?;
    Ok(())
}

/// Held while settings are applied; the system lets go of it if the helper dies.
fn apply_lock(paths: &Paths) -> Result<fs::File> {
    fs::File::create(paths.env.with_file_name("apply.lock")).map_err(|e| format!("lock: {e}"))
}

fn apply(paths: &Paths, args: &Json) -> Result<Json> {
    // A second apply waits its turn, so it never saves unproven files as the good ones.
    let lock = apply_lock(paths)?;
    lock.lock().map_err(|e| format!("lock: {e}"))?;
    let old = settings(paths)?;
    let empty = obj([]);
    let value = checked(paths, &old, args.get("settings").unwrap_or(&empty))?;
    // A rehearsal: the change is treated as failed, to see that the old settings come back.
    let rehearse = args.get("rehearse") == Some(&Json::Bool(true));
    if args.get("force") != Some(&Json::Bool(true)) && busy(paths) > 0 {
        return Ok(obj([("busy", n(busy(paths)))]));
    }
    // What only the gateway reads leaves the engine running.
    let gateway_only = Settings {
        threshold: value.threshold,
        listen: value.listen.clone(),
        timeout: value.timeout,
        auth: value.auth,
        ..old.clone()
    };
    let engine_changed = rehearse || gateway_only != value;
    let files = [&paths.yaml, &paths.env];
    for path in files {
        fs::copy(path, previous(path)).map_err(|e| format!("backup: {e}"))?;
    }
    let restore = || -> Result<()> {
        for path in files {
            fs::copy(previous(path), path).map_err(|e| format!("restore: {e}"))?;
        }
        Ok(())
    };
    write(paths, &value)?;
    if engine_changed {
        restart_engine()?;
        if rehearse || !wait_for_engine(paths)? {
            restore()?;
            restart_engine()?;
            let ok = Json::Bool(wait_for_engine(paths)?);
            return Ok(obj([
                ("restored", Json::Bool(true)),
                ("rehearsed", Json::Bool(rehearse)),
                ("ok", ok),
            ]));
        }
    }
    systemctl(&["restart", PROXY_UNIT])?;
    // Where agents connect, or how: make sure the gateway still answers there.
    if value.listen != old.listen || value.auth != old.auth {
        let answers = (0..15).any(|_| {
            std::thread::sleep(Duration::from_secs(1));
            gateway_status(paths, &value).is_some()
        });
        if !answers {
            restore()?;
            let mut ok = true;
            if engine_changed {
                restart_engine()?;
                ok = wait_for_engine(paths)?;
            }
            systemctl(&["restart", PROXY_UNIT])?;
            return Ok(obj([
                ("restored", Json::Bool(true)),
                ("gateway", Json::Bool(true)),
                ("ok", Json::Bool(ok)),
            ]));
        }
    }
    Ok(obj([
        ("ok", Json::Bool(true)),
        ("restarted_engine", Json::Bool(engine_changed)),
    ]))
}

fn logs(args: &Json) -> Result<Json> {
    let text = run(
        "journalctl",
        &["--user", "-u", unit(args)?, "-n", "1000", "--no-pager", "-o", "short"],
    )?;
    Ok(obj([("lines", Json::Array(text.lines().map(s).collect()))]))
}

fn config(paths: &Paths) -> Result<Json> {
    let files = Json::Array(vec![
        s(paths.yaml.display().to_string()),
        s(paths.env.display().to_string()),
    ]);
    let said = run(
        "journalctl",
        &[
            "--user",
            "-u",
            ENGINE_UNIT,
            "-g",
            "vram_(weights|kv) ",
            "-n",
            "2",
            "-o",
            "cat",
            "--no-pager",
        ],
    )
    .unwrap_or_default();
    // GiB the engine reported when it last started.
    let gib = |name: &str| {
        let line = said.lines().rev().find(|l| l.contains(name))?;
        line.split_once(name)?.1.split_whitespace().next()?.parse::<f64>().ok()
    };
    let memory = obj([
        ("weights", gib("vram_weights").map_or(Json::Null, n)),
        ("kv", gib("vram_kv").map_or(Json::Null, n)),
    ]);
    Ok(obj([
        ("engine", s(read(&paths.yaml)?)),
        ("proxy", s(read(&paths.env)?)),
        ("files", files),
        ("memory", memory),
    ]))
}

fn number_in(entry: &Json, key: &str) -> Option<f64> {
    match entry.get(key) {
        Some(Json::Number(n)) => n.parse().ok(),
        _ => None,
    }
}

/// What was recorded in the last `minutes` (0: everything): the charts in at most 300 steps,
/// the latest requests and events, and how many requests there were.
fn past(paths: &Paths, args: &Json) -> Result<Json> {
    const STEPS: u64 = 300;
    let minutes = number_in(args, "minutes").unwrap_or(1440.0).max(0.0) as u64;
    let since = if minutes == 0 {
        0
    } else {
        history::now().saturating_sub(minutes * 60)
    };
    let db = history::open(&paths.history)?;
    let from = Value::Int(since as i64);
    // The steps cover what was recorded, not the whole range, so a young history is not squashed.
    let first = db
        .query("SELECT min(at) FROM (SELECT min(at) AS at FROM samples WHERE at >= ?1 UNION ALL SELECT min(at) FROM requests WHERE at >= ?1)", &[Value::Int(since as i64)])?
        .first()
        .map_or(0, |r| r.int(0) as u64);
    let start = if first == 0 { history::now() } else { first };
    let step = Value::Int((history::now().saturating_sub(start) / STEPS).max(10) as i64);
    // The card and the context come from the samples; the speeds from the requests
    // themselves, so they also cover the time before sampling began. No value, no point.
    let samples = history::rows(
        &db,
        "SELECT json_object('at', min(at), 'busy', round(avg(busy), 1), 'speed', round(avg(speed), 1),
           'read', round(avg(\"read\"), 1), 'context', round(max(context), 1))
         FROM (
           SELECT at, busy, NULL AS speed, NULL AS \"read\", 100.0 * used / pool AS context FROM samples WHERE at >= ?1
           UNION ALL
           SELECT at, NULL, iif(output >= 16, speed, NULL), iif(first > 0 AND context - cached >= 256, (context - cached) / first, NULL), NULL
           FROM requests WHERE at >= ?1
         ) GROUP BY at / ?2 ORDER BY at / ?2",
        &[from, step],
    )?;
    let from = || Value::Int(since as i64);
    let requests = history::rows(
        &db,
        "SELECT json_object('t', at, 'path', path, 'ok', json(iif(ok, 'true', 'false')), 'first', iif(typeof(first) = 'text', NULL, first), 'total', iif(typeof(total) = 'text', NULL, total),
           'messages', messages, 'context', context, 'thoughts', thoughts, 'repeats', repeats,
           'id', engine_id, 'tools', tools, 'cached', cached, 'output', output, 'reasoning', reasoning, 'speed', iif(typeof(speed) = 'text', NULL, speed), 'finish', finish)
         FROM requests WHERE at >= ?1 ORDER BY at DESC, rowid DESC LIMIT 500",
        &[from()],
    )?;
    let events = history::rows(
        &db,
        "SELECT json_object('t', at, 'what', what, 'outcome', outcome)
         FROM events WHERE at >= ?1 ORDER BY at DESC, rowid DESC LIMIT 200",
        &[from()],
    )?;
    let counts = db.query(
        "SELECT count(*), coalesce(sum(NOT ok), 0) FROM requests WHERE at >= ?1",
        &[from()],
    )?;
    let count = |i| n(counts.first().map_or(0, |r| r.int(i)));
    Ok(obj([
        ("samples", Json::Array(samples)),
        ("requests", Json::Array(requests)),
        ("events", Json::Array(events)),
        ("total", count(0)),
        ("failed", count(1)),
    ]))
}

/// Keep a note of what was done from the app, and how it went.
fn note(paths: &Paths, action: &str, args: &Json, result: &Json) {
    let text = |key: &str| args.get(key).and_then(Json::as_str).unwrap_or("");
    let what = match action {
        "control" => format!("{} {}", text("verb"), text("service")),
        "boot" => format!(
            "start at boot {}",
            if args.get("on") == Some(&Json::Bool(true)) {
                "on"
            } else {
                "off"
            }
        ),
        "apply" => {
            if args.get("rehearse") == Some(&Json::Bool(true)) {
                let outcome = if result.get("ok") == Some(&Json::Bool(true)) {
                    "old settings are back"
                } else {
                    "failed"
                };
                return history::add(
                    &paths.history,
                    "events",
                    vec![("what", s("rollback rehearsal")), ("outcome", s(outcome))],
                );
            }
            let mut settings = String::new();
            args.get("settings").unwrap_or(&Json::Null).write(&mut settings);
            format!("settings {settings}")
        }
        _ => return,
    };
    if result.get("busy").is_some() {
        return; // nothing was done: the app asks first
    }
    let outcome = match (result.get("error").and_then(Json::as_str), result.get("restored")) {
        (Some(error), _) => error.to_owned(),
        (None, Some(_)) => "failed, the old settings are back".to_owned(),
        _ => "done".to_owned(),
    };
    history::add(
        &paths.history,
        "events",
        vec![("what", s(what)), ("outcome", s(outcome))],
    );
}

fn main() {
    let action = env::args().nth(1).unwrap_or_default();
    let mut input = String::new();
    let _ = std::io::stdin().take(1 << 20).read_to_string(&mut input);
    let paths = Paths::new();
    let result = Json::parse(if input.trim().is_empty() { "{}" } else { &input })
        .ok_or_else(|| "bad arguments".to_owned())
        .map_err(|e| (Json::Null, e))
        .and_then(|args| {
            match action.as_str() {
                "status" => status(&paths),
                "control" => control(&paths, &args),
                "boot" => boot(&args),
                "apply" => apply(&paths, &args),
                "logs" => logs(&args),
                "config" => config(&paths),
                "key" => key(&paths),
                "history" => past(&paths, &args),
                _ => Err("unknown action".into()),
            }
            .map_err(|e| (args.clone(), e))
            .map(|result| (args, result))
        });
    let (args, result) = result.unwrap_or_else(|(args, e)| (args, obj([("error", s(e))]))); // the app shows it
    note(&paths, &action, &args, &result);
    let mut out = String::new();
    result.write(&mut out);
    println!("{out}");
}
