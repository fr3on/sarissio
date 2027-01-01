//! The settings: reading them, checking a change, writing it.

use crate::arch;
use std::fs::{self, File};
use std::io::Read as _;
use std::net::{SocketAddr, TcpListener};
use std::path::Path;

use sarissio_common::gpu;
use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj, s};

use crate::engine::{decides, models};
use crate::keys::{key_file, key_in_use, make_key};
use crate::paths::Paths;
use crate::system::{put, read};
use crate::Result;

/// Gateway and engine values used when the settings file does not say.
const TIMEOUT: i64 = 120;
const KEEPALIVE: i64 = 10;
const CACHE: &str = "bf16";
pub const CONTEXTS: [i64; 4] = [65536, 131072, 262144, 524288]; // a model trained on less uses its own limit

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
    /// How finely the engine keeps its cache of tokens: `bf16` (its default) or `i8`.
    pub cache: String,
    /// Tokens guessed ahead a step; -1 when the file leaves it to the engine.
    pub guess: i64,
    /// How two or more cards work: "pool" one model over all of them, "each" a model on each,
    /// "one" only the first card; empty leaves it to the engine.
    pub split: String,
    /// Whether the first model is given the memory a second one would leave unused.
    pub spare: bool,
    /// Chat memory the owner chose for the first model, in tokens; 0 to have it worked out.
    pub room: i64,
    pub headroom: i64,
    /// SGLang: the percent of each card's memory it may take; 0 leaves it to the engine.
    pub share: i64,
    /// SGLang: the cards one model is spread over.
    pub tp: i64,
    pub model: String,
    /// The decision model loaded beside it, by file name; empty for none.
    pub second: String,
    pub threshold: f64,
    pub listen: String,
    pub timeout: i64,
    pub keepalive: i64,
    pub auth: bool,
    /// Whether the two ports speak TLS; on while there is a certificate.
    pub https: bool,
}

impl Settings {
    pub fn json(&self) -> Json {
        obj([
            ("seqs", n(self.seqs)),
            ("context", n(self.context)),
            ("cache", s(self.cache.clone())),
            ("guess", n(self.guess)),
            ("split", s(self.split.clone())),
            ("spare", Json::Bool(self.spare)),
            ("room", n(self.room)),
            ("headroom", n(self.headroom)),
            ("share", n(self.share)),
            ("tp", n(self.tp)),
            ("model", s(self.model.clone())),
            ("second", s(self.second.clone())),
            ("threshold", n(self.threshold)),
            ("listen", s(self.listen.clone())),
            ("timeout", n(self.timeout)),
            ("keepalive", n(self.keepalive)),
            ("auth", Json::Bool(self.auth)),
            ("https", Json::Bool(self.https)),
        ])
    }
}

/// Radiance was never set up here: neither its settings file nor its folder. The server's
/// engine, such as SGLang, is run by hand. On an NVIDIA server a folder holding only downloaded
/// models is not Radiance's set up.
pub fn external(paths: &Paths) -> bool {
    !crate::sglang::used(paths)
        && !paths.yaml.exists()
        && (!paths.engine_dir.exists() || gpu::nvidia_only() && only_downloads(&paths.engine_dir))
}

/// Whether a folder holds nothing but model files and their cards.
fn only_downloads(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|entries| {
        entries.flatten().all(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with('.') || [".rad", ".json", ".part"].iter().any(|end| name.ends_with(end))
        })
    })
}

/// What is known without Radiance's file: the gateway's own settings. The rest is left empty.
fn external_settings(paths: &Paths) -> Settings {
    let env = environment(paths).unwrap_or_default();
    let field = |name: &str| env.iter().find(|f| f.0 == name).map(|f| f.1.as_str());
    Settings {
        listen: field("LISTEN").unwrap_or("").to_owned(),
        timeout: TIMEOUT,
        keepalive: KEEPALIVE,
        auth: field("GATEWAY_EXTRA").is_some_and(|e| e.contains("--key-file")),
        https: crate::certificate::on(paths),
        seqs: 0,
        context: 0,
        cache: CACHE.to_owned(),
        guess: -1,
        split: String::new(),
        spare: false,
        room: 0,
        headroom: 0,
        share: 0,
        tp: 1,
        model: String::new(),
        second: String::new(),
        threshold: field("THRESHOLD").and_then(|t| t.parse().ok()).unwrap_or(0.6),
    }
}

pub fn settings(paths: &Paths) -> Result<Settings> {
    if external(paths) {
        return Ok(external_settings(paths));
    }
    if crate::sglang::used(paths) {
        let engine = crate::sglang::engine(paths)?;
        return Ok(Settings {
            model: engine.model,
            context: engine.context,
            seqs: engine.seqs,
            share: engine.share,
            tp: engine.tp,
            cache: engine.cache,
            ..external_settings(paths)
        });
    }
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
        https: crate::certificate::on(paths),
        seqs: int("max-num-seqs")?,
        context: int("max-model-len")?,
        cache: yaml_value(&text[first_model(&text)], "kv-cache-dtype")
            .unwrap_or(CACHE)
            .to_owned(),
        guess: yaml_value(&text[first_model(&text)], "num-speculative-tokens")
            .and_then(|v| v.parse().ok())
            .unwrap_or(-1),
        split: ["pool", "each", "one"]
            .into_iter()
            .find(|mode| text.lines().any(|l| l.trim_end().ends_with(&format!("{SPLIT} {mode}"))))
            .unwrap_or("")
            .to_owned(),
        spare: !text.lines().any(|l| l.trim_end() == NO_SPARE),
        room: text
            .lines()
            .find_map(|l| l.strip_prefix(CHOSEN)?.trim().parse().ok())
            .unwrap_or(0),
        headroom: int("gpu-headroom-mib")?,
        share: 0,
        tp: 1,
        model: model.rsplit('/').next().unwrap_or(model).to_owned(),
        second: second_block(&text)
            .and_then(|block| yaml_value(&text[block], "model"))
            .map_or(String::new(), |path| path.rsplit('/').next().unwrap_or(path).to_owned()),
        threshold: threshold.map_or(Ok(0.6), |f| {
            f.parse().map_err(|_| "THRESHOLD is not a number".to_owned())
        })?,
    })
}

/// Inkling-2's drafter reads the guesses and one more as a block, which has to be a power of two,
/// and the engine does not start otherwise. It was trained on a block of 8.
fn blocks(paths: &Paths, model: &str) -> bool {
    let mut head = Vec::new();
    let Ok(file) = File::open(paths.engine_dir.join(model)) else {
        return false;
    };
    // The architecture is named near the start of the file.
    file.take(65536).read_to_end(&mut head).is_ok() && head.windows(8).any(|w| w == b"Inkling2")
}

/// The guess-ahead to load `model` with: what it needs, and back to 8 when leaving one that needed 7.
fn guess_for(paths: &Paths, old: &str, model: &str, guess: i64) -> i64 {
    if blocks(paths, model) {
        if guess > 0 && !(guess as u64 + 1).is_power_of_two() {
            return 7;
        }
    } else if guess == 7 && old != model && blocks(paths, old) {
        return 8;
    }
    guess
}

/// Whether what the two model files put on the card is smaller than it, when its size is known.
/// An n-gram table the settings keep off the card is not counted.
fn fit(paths: &Paths, value: &Settings) -> bool {
    let said = std::env::var("STUDIO_VRAM").ok().and_then(|n| n.parse().ok());
    let Some(card) = said.or_else(|| gpu::card().map(|c| c.0)) else {
        return true;
    };
    let size = |file: &str| models(paths).iter().find(|m| m.0 == file).map_or(0, |m| m.1);
    let text = read(&paths.yaml).unwrap_or_default();
    let off = matches!(
        yaml_value(&text[first_model(&text)], "ngram-placement"),
        Some("ram" | "disk")
    );
    let table = if off {
        arch::lookup_bytes(&paths.engine_dir.join(&value.model))
    } else {
        0
    };
    size(&value.model).saturating_sub(table) + size(&value.second) <= card
}

/// The settings asked for, if every one is allowed.
pub fn checked(paths: &Paths, old: &Settings, new: &Json) -> Result<Settings> {
    let mut value = old.clone();
    let int = |key: &str, keep: i64, message: &str| match new.get(key) {
        None => Ok(keep),
        Some(Json::Number(n)) => n.parse::<i64>().map_err(|_| message.to_owned()),
        Some(_) => Err(message.to_owned()),
    };
    value.seqs = int("seqs", old.seqs, "agents at once: 1 to 32")?;
    if !(1..=32).contains(&value.seqs) {
        return Err("agents at once: 1 to 32".into());
    }
    let contexts = format!("context: {}", CONTEXTS.map(|c| c.to_string()).join(", "));
    value.context = int("context", old.context, &contexts)?;
    if !CONTEXTS.contains(&value.context) {
        return Err(contexts);
    }
    if let Some(cache) = new.get("cache") {
        value.cache = cache.as_str().unwrap_or("").to_owned();
        if value.cache != old.cache && !["i8", "bf16"].contains(&value.cache.as_str()) {
            return Err("cache precision: i8 or bf16".into());
        }
    }
    let guesses = "guess-ahead tokens: 0 to 8";
    value.guess = int("guess", old.guess, guesses)?;
    if value.guess != old.guess && !(0..=8).contains(&value.guess) {
        return Err(guesses.into());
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
    // The kind is checked when the model changes: a card can be read anew while it is loaded.
    let chats = value.model == old.model || !decides(paths, &value.model);
    if !models(paths).iter().any(|m| m.0 == value.model) || !chats {
        return Err("no such model file".into());
    }
    value.guess = guess_for(paths, &old.model, &value.model, value.guess);
    if let Some(second) = new.get("second") {
        value.second = second.as_str().ok_or("no such decision model")?.to_owned();
        let here = models(paths).iter().any(|m| m.0 == value.second);
        if value.second != old.second && !value.second.is_empty() && !(here && decides(paths, &value.second)) {
            return Err("no such decision model".into());
        }
    }
    // Two models on one card must both fit on it: the engine hangs on loading a pair that
    // does not, rather than saying so. A file larger than the card only runs alone.
    let split = new.get("split").and_then(Json::as_str).unwrap_or(&old.split);
    let shared = !value.second.is_empty() && (cards() < 2 || split == "one");
    if shared && (value.model != old.model || value.second != old.second) && !fit(paths, &value) {
        if value.second != old.second {
            return Err(format!(
                "{} does not fit on the card beside {}",
                value.second, value.model
            ));
        }
        value.second = String::new();
    }
    if let Some(split) = new.get("split") {
        value.split = split.as_str().unwrap_or("?").to_owned();
    }
    // A model on each card ends with the second model.
    if value.split == "each" && value.second.is_empty() && !old.second.is_empty() {
        value.split = String::new();
    }
    if value.split != old.split {
        match value.split.as_str() {
            "" | "one" => {}
            "pool" | "each" if cards() < 2 => return Err("split mode: needs two or more cards".into()),
            "each" if value.second.is_empty() => return Err("split mode: add a second model first".into()),
            "pool" | "each" => {}
            _ => return Err("split mode: pool, each or one".into()),
        }
    }
    if let Some(spare) = new.get("spare") {
        let Json::Bool(spare) = spare else {
            return Err("room for chats: true or false".into());
        };
        value.spare = *spare;
    }
    let rooms = "chat memory: 65536 to 4194304 tokens, or 0 for automatic";
    value.room = int("room", old.room, rooms)?;
    if value.room != 0 && !(65536..=4194304).contains(&value.room) {
        return Err(rooms.into());
    }
    // The engine keeps room for one full chat whatever it is told.
    if value.room != old.room && value.room != 0 && value.room < value.context / 1000 * 1000 {
        return Err("chat memory: at least one full chat; lower the context size to go below that".into());
    }
    network(old, new, &mut value)?;
    let beats = "heartbeat: 1 to 60 seconds";
    value.keepalive = int("keepalive", old.keepalive, beats)?;
    if !(1..=60).contains(&value.keepalive) {
        return Err(beats.into());
    }
    Ok(value)
}

/// The choices that are the gateway's, whatever engine is behind it.
pub fn network(old: &Settings, new: &Json, value: &mut Settings) -> Result<()> {
    let int = |key: &str, keep: i64, message: &str| match new.get(key) {
        None => Ok(keep),
        Some(Json::Number(n)) => n.parse::<i64>().map_err(|_| message.to_owned()),
        Some(_) => Err(message.to_owned()),
    };
    let timeouts = "stalled client timeout: 30 to 900 seconds";
    value.timeout = int("timeout", old.timeout, timeouts)?;
    if value.timeout != old.timeout && !(30..=900).contains(&value.timeout) {
        return Err(timeouts.into());
    }
    match new.get("auth") {
        None => {}
        Some(Json::Bool(on)) => value.auth = *on,
        Some(_) => return Err("API key: on or off".into()),
    }
    match new.get("https") {
        None => {}
        Some(Json::Bool(on)) => value.https = *on,
        Some(_) => return Err("HTTPS: on or off".into()),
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
    Ok(())
}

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

/// Set `key` in one model's lines, adding it under `model:` when it is not there yet.
fn set_or_add(own: &str, key: &str, new: &str) -> Result<String> {
    if yaml_value(own, key).is_some() {
        return replace_value(own, key, new);
    }
    let mut at = 0;
    for line in own.split_inclusive('\n') {
        at += line.len();
        if line.trim_start().starts_with("model:") {
            let indent = &line[..line.len() - line.trim_start().len()];
            let gap = if line.ends_with('\n') { "" } else { "\n" };
            return Ok(format!("{}{gap}{indent}{key}: {new}\n{}", &own[..at], &own[at..]));
        }
    }
    Err("cannot find model in the settings file".into())
}

/// With `on`, the first model is loaded before the server answers, so a second one cannot be
/// loaded ahead of it. Our line carries a comment, so one written by hand stays as it is.
pub fn preload_first(text: &str, on: bool) -> Result<String> {
    let block = first_model(text);
    let ours = format!("preload: {PRELOAD}");
    let mut own: String = text[block.clone()]
        .split_inclusive('\n')
        .filter(|l| l.trim() != ours)
        .collect();
    if on && !own.lines().any(|l| l.trim_start().starts_with("preload:")) {
        own = set_or_add(&own, "preload", PRELOAD)?;
    }
    let mut text = text.to_owned();
    text.replace_range(block, &own);
    Ok(text)
}

/// Where the first model's own settings are, when the file lists models by name. The app
/// sets that one; any listed after it (a decision model) keep their values. A file without
/// the list is one model's from top to bottom.
fn first_model(text: &str) -> std::ops::Range<usize> {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let (mut at, mut start, mut depth) = (0, None, None);
    let mut listed = false;
    for line in text.split_inclusive('\n') {
        let blank = line.trim().is_empty() || line.trim_start().starts_with('#');
        if let (Some(from), Some(depth)) = (start, depth) {
            if !blank && indent(line) <= depth {
                return from..at;
            }
        } else if listed && !blank {
            (start, depth) = (Some(at), Some(indent(line)));
        } else if line.trim_end() == "models:" {
            listed = true;
        }
        at += line.len();
    }
    start.unwrap_or(0)..text.len()
}

/// The name the second model is served under, and its lines in the settings file.
const SECOND: &str = "d1";
/// The comment tells our line from one written by hand.
const PRELOAD: &str = "true  # Sarissio: loaded before the second model";

fn second_block(text: &str) -> Option<std::ops::Range<usize>> {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let (mut at, mut found) = (first_model(text).end, None);
    for line in text[at..].split_inclusive('\n') {
        let blank = line.trim().is_empty() || line.trim_start().starts_with('#');
        match found {
            Some((from, depth)) if !blank && indent(line) <= depth => return Some(from..at),
            None if line.trim() == format!("{SECOND}:") && indent(line) > 0 => found = Some((at, indent(line))),
            None if !blank && indent(line) == 0 => return None,
            _ => {}
        }
        at += line.len();
    }
    found.map(|(from, _)| from..text.len())
}

/// Load `file` beside the first model, or take the second one out when it is empty.
fn set_second(paths: &Paths, text: &mut String, file: &str) -> Result<()> {
    if let Some(block) = second_block(text) {
        text.replace_range(block, "");
    }
    if file.is_empty() {
        return Ok(());
    }
    if !text.lines().any(|line| line.trim_end() == "models:") {
        return Err("the settings file does not list models by name".into());
    }
    let end = first_model(text).end;
    let first = if text[..end].ends_with('\n') { "" } else { "\n" };
    let path = paths.engine_dir.join(file).display().to_string();
    // Without a minimum of its own, the engine leaves a decision model beside a large one so
    // little cache that it refuses prompts of a couple of hundred tokens.
    let block = format!(
        "{first}  {SECOND}:\n    model: {path}\n    max-model-len: 4096\n    max-num-seqs: 4\n    flex: {{kv: {{min-tokens: 8192}}}}\n"
    );
    text.insert_str(end, &block);
    Ok(())
}

/// Ends the lines that say how the cards are used, followed by the mode.
const SPLIT: &str = "# Sarissio split:";

/// The cards to split over. A test says how many it pretends to have.
pub fn cards() -> usize {
    let said = std::env::var("STUDIO_CARDS").ok().and_then(|n| n.parse().ok());
    said.unwrap_or_else(gpu::count)
}

/// Write the lines for `split` into both models' settings, in place of those written before.
fn set_split(text: &mut String, split: &str) -> Result<()> {
    *text = text.split_inclusive('\n').filter(|l| !l.contains(SPLIT)).collect();
    // The engine splits a model over 2, 3, 4 or 8 cards.
    let over = match cards() {
        n @ 0..=3 => n,
        n @ 4..=7 => n.min(4),
        _ => 8,
    };
    let (key, value) = match split {
        "pool" => ("tp", over.to_string()),
        "each" | "one" => ("cards", "[0]".to_owned()),
        _ => return Ok(()),
    };
    let block = first_model(text);
    let own = set_or_add(&text[block.clone()], key, &format!("{value}  {SPLIT} {split}"))?;
    text.replace_range(block, &own);
    if let (Some(block), "each" | "one") = (second_block(text), split) {
        let card = if split == "each" { "[1]" } else { "[0]" };
        let own = set_or_add(&text[block.clone()], "cards", &format!("{card}  {SPLIT} {split}"))?;
        text.replace_range(block, &own);
    }
    Ok(())
}

/// The line that keeps the first model to one full chat when it shares its card.
const NO_SPARE: &str = "# Sarissio: spare memory left unused";

/// Begins the line that keeps the chat memory the owner chose.
const CHOSEN: &str = "# Sarissio chat memory:";

/// Ends the line this app adds itself, so it never touches one written by hand.
const ROOM: &str = "# set by Sarissio, for the room beside the second model";

/// The file with the first model asking for room for `tokens` of chat, or unchanged when
/// its `flex` was written by hand.
///
/// The engine gives a model that shares a card only what one full chat needs, and leaves the
/// rest unused; a minimum of its own cache raises that.
pub fn with_room(text: &str, tokens: i64) -> Result<String> {
    with_flex(text, &format!("min-tokens: {tokens}"))
}

/// As `with_room`, holding the chat memory to `tokens`, so it can be made smaller too.
pub fn with_size(text: &str, tokens: i64) -> Result<String> {
    with_flex(text, &format!("min-tokens: {tokens}, max-tokens: {tokens}"))
}

fn with_flex(text: &str, kv: &str) -> Result<String> {
    let mut text = without_room(text);
    let block = first_model(&text);
    if !text[block.clone()].lines().any(|l| l.trim_start().starts_with("flex:")) {
        let line = format!("{{kv: {{{kv}}}}}  {ROOM}");
        let own = set_or_add(&text[block.clone()], "flex", &line)?;
        text.replace_range(block, &own);
    }
    Ok(text)
}

pub fn without_room(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|line| !line.trim_end().ends_with(ROOM))
        .collect()
}

pub fn write(paths: &Paths, value: &Settings) -> Result<()> {
    let mut text = read(&paths.yaml)?;
    let model = paths.engine_dir.join(&value.model).display().to_string();
    let block = first_model(&text);
    let mut own = text[block.clone()].to_owned();
    for (key, new) in [
        ("max-num-seqs", value.seqs.to_string()),
        ("max-model-len", value.context.to_string()),
        ("model", model),
    ] {
        own = replace_value(&own, key, &new)?;
    }
    // Both are left out of the file until they differ from what the engine would do anyway.
    if value.cache != yaml_value(&own, "kv-cache-dtype").unwrap_or(CACHE) {
        own = set_or_add(&own, "kv-cache-dtype", &value.cache)?;
    }
    if value.guess >= 0 {
        own = set_or_add(&own, "num-speculative-tokens", &value.guess.to_string())?;
    }
    text.replace_range(block, &own);
    text = replace_value(&text, "gpu-headroom-mib", &value.headroom.to_string())?;
    let had = second_block(&text)
        .and_then(|block| yaml_value(&text[block], "model"))
        .map_or("", |path| path.rsplit('/').next().unwrap_or(path));
    // Left as it is unless changed, so a file kept somewhere else stays where it is.
    let had_second_changed = had != value.second;
    if had_second_changed {
        set_second(paths, &mut text, &value.second)?;
    }
    // Only when it changed, or the second model's lines were just written anew.
    let was = text
        .lines()
        .find_map(|l| l.split_once(SPLIT))
        .map_or("", |f| f.1.trim());
    if was != value.split || had_second_changed {
        set_split(&mut text, &value.split)?;
    }
    text = text
        .split_inclusive('\n')
        .filter(|l| l.trim_end() != NO_SPARE && !l.starts_with(CHOSEN))
        .collect();
    if value.room > 0 {
        text = format!("{CHOSEN} {}\n{text}", value.room);
    }
    if !value.spare {
        text = format!("{NO_SPARE}\n{text}");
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
    put(&paths.yaml, &text)?;
    write_env(paths, value)
}

/// The gateway's file.
pub fn write_env(paths: &Paths, value: &Settings) -> Result<()> {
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
    put(
        &paths.env,
        &values.iter().map(|(k, v)| format!("{k}={v}\n")).collect::<String>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_key_is_added_under_the_model() {
        let own = "  qwen4:\n    model: /m.rad\n    max-num-seqs: 16\n";
        let added = set_or_add(own, "kv-cache-dtype", "i8").unwrap();
        assert_eq!(
            added,
            "  qwen4:\n    model: /m.rad\n    kv-cache-dtype: i8\n    max-num-seqs: 16\n"
        );
        assert!(set_or_add(&added, "kv-cache-dtype", "bf16")
            .unwrap()
            .contains("kv-cache-dtype: bf16\n"));
    }

    #[test]
    fn only_our_own_preload_line_is_taken_out_again() {
        let yaml = "models:\n  qwen4:\n    model: /m/a.rad\n  d1:\n    model: /m/b.rad\n";
        let on = preload_first(yaml, true).unwrap();
        assert_eq!(preload_first(&on, true).unwrap(), on);
        assert!(on.find("preload: true").unwrap() < on.find("d1:").unwrap());
        assert_eq!(preload_first(&on, false).unwrap(), yaml);
        let by_hand = yaml.replace("a.rad\n", "a.rad\n    preload: false\n");
        assert_eq!(preload_first(&by_hand, true).unwrap(), by_hand);
        assert_eq!(preload_first(&by_hand, false).unwrap(), by_hand);
    }
}

#[cfg(test)]
mod guess_tests {
    use super::*;

    fn plain_settings() -> Settings {
        Settings {
            seqs: 8,
            context: CONTEXTS[0],
            cache: "i8".into(),
            guess: -1,
            split: String::new(),
            spare: true,
            room: 0,
            headroom: 512,
            share: 0,
            tp: 1,
            model: "a.rad".into(),
            second: String::new(),
            threshold: 0.8,
            listen: "127.0.0.1".into(),
            timeout: 600,
            keepalive: 15,
            auth: false,
            https: false,
        }
    }

    #[test]
    fn a_loaded_model_can_be_relabelled_but_a_decision_model_cannot_be_switched_to() {
        let folder = std::env::temp_dir().join(format!("sarissio-kind-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for file in ["a.rad", "b.rad"] {
            std::fs::write(folder.join(file), "RAD1 architectures Qwen").unwrap();
            let card = folder.join(file).with_extension("json");
            std::fs::write(card, r#"{"task":"decision"}"#).unwrap();
        }
        let mut paths = Paths::new();
        paths.engine_dir = folder.clone();
        let old = plain_settings();
        let asked = |text: &str| checked(&paths, &old, &Json::parse(text).unwrap());

        assert_eq!(asked(r#"{"seqs":4}"#).map(|v| v.seqs), Ok(4));
        assert!(asked(r#"{"model":"b.rad"}"#).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn loading_a_model_sets_the_guess_ahead_it_needs() {
        let folder = std::env::temp_dir().join(format!("guess-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("ink.rad"),
            "RAD1 architectures Inkling2LoopForConditionalGeneration",
        )
        .unwrap();
        std::fs::write(folder.join("other.rad"), "RAD1 architectures Qwen").unwrap();
        let mut paths = Paths::new();
        paths.engine_dir = folder.clone();
        assert_eq!(guess_for(&paths, "other.rad", "ink.rad", 8), 7);
        assert_eq!(guess_for(&paths, "ink.rad", "ink.rad", 8), 7);
        for kept in [0, 3, 7] {
            assert_eq!(guess_for(&paths, "other.rad", "ink.rad", kept), kept);
        }
        assert_eq!(guess_for(&paths, "ink.rad", "other.rad", 7), 8);
        assert_eq!(guess_for(&paths, "other.rad", "other.rad", 7), 7);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
