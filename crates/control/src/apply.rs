//! `apply`: change the settings, and put the old ones back if the server does not work.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::certificate;
use crate::keys::key_file;
use sarissio_common::gpu;
use sarissio_common::install::{ENGINE_UNIT, GATEWAY_UNIT};
use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj};

use crate::client::fetch;
use crate::engine::{busy, engine_stats, gateway_status, models};
use crate::paths::Paths;
use crate::settings::{
    checked, preload_first, settings, with_room, with_size, without_room, write, Settings, CONTEXTS,
};
use crate::system::{put, read, run, run_checked, service, systemctl};
use crate::Result;

/// How long a load may take; shorter in tests.
fn load_limit() -> Duration {
    let set = std::env::var("STUDIO_LOAD_LIMIT").ok().and_then(|s| s.parse().ok());
    Duration::from_secs(set.unwrap_or(240))
}
const ROOMS: &str = "room.json";
const LOADS: &str = "load-times.json";
/// The pairs that hung until the first model was loaded ahead of the second.
const HANGS: &str = "hangs.json";

/// The engine is up and answers a real question.
pub fn wait_for_engine(paths: &Paths) -> Result<bool> {
    Ok(wait_for_engine_within(paths, load_limit())? == Some(true))
}

/// `None` when no answer came in time, as from an engine that hangs; a crash is an answer.
fn wait_for_engine_within(paths: &Paths, limit: Duration) -> Result<Option<bool>> {
    let deadline = Instant::now() + limit;
    let restarts = service(ENGINE_UNIT)?.restarts; // any change from here is a crash
    let wait = limit.min(Duration::from_secs(120));
    let mut refused = None;
    while Instant::now() < deadline {
        if engine_stats(paths).is_some() {
            let body = r#"{"model":"qwen4","max_tokens":300,"reasoning_effort":"low","messages":[{"role":"user","content":"Reply with the word ready."}]}"#;
            let asked = Instant::now();
            if let Some(reply) = fetch(&paths.engine, "/v1/chat/completions", Some(body), wait) {
                let said = match reply.get("choices") {
                    Some(Json::Array(c)) => c.first().and_then(|c| c.get("message")?.get("content")?.as_str()),
                    _ => None,
                };
                return Ok(Some(said.unwrap_or("").to_lowercase().contains("ready")));
            }
            // A request refused or cut off can pass; one that stays so is an answer. One
            // that was waited on to the end is not, and the deadline settles it.
            if asked.elapsed() < wait && refused.get_or_insert(asked).elapsed() >= Duration::from_secs(15) {
                return Ok(Some(false));
            }
        }
        let now = service(ENGINE_UNIT)?;
        if now.state == "failed" || now.restarts != restarts {
            return Ok(Some(false));
        }
        std::thread::sleep(Duration::from_secs(3).min(limit));
    }
    Ok(None)
}

/// Chat context the first model has room for.
fn room(paths: &Paths) -> i64 {
    let stats = engine_stats(paths);
    match stats.as_ref().and_then(|s| s.get("kv_tokens_total")) {
        Some(Json::Number(n)) => n.parse().unwrap_or(0),
        _ => 0,
    }
}

fn second_loaded(paths: &Paths) -> bool {
    let health = fetch(&paths.engine, "/health", None, Duration::from_secs(5));
    health.as_ref().and_then(|h| h.get("models")?.get("d1")?.as_str()) == Some("resident")
}

/// The largest number of sixteenths of a full chat that `fits`, between one chat and two.
fn largest(mut fits: impl FnMut(i64) -> Result<bool>) -> Result<Option<i64>> {
    let (mut low, mut high, mut best) = (16, 32, None);
    while high - low > 1 {
        let middle = (low + high) / 2;
        if fits(middle)? {
            (low, best) = (middle, Some(middle));
        } else {
            high = middle;
        }
    }
    Ok(best)
}

/// What decides how much room a pair gets: the settings before any room is asked for, both
/// files, the engine and the card.
fn pair(paths: &Paths, plain: &str, value: &Settings) -> String {
    let there = models(paths);
    let size = |file: &str| there.iter().find(|m| m.0 == file).map_or(0, |m| m.1);
    let mut hash = DefaultHasher::new();
    (plain, value.context, size(&value.model), size(&value.second)).hash(&mut hash);
    (crate::update::radiance_version(paths), gpu::card().map(|c| c.0)).hash(&mut hash);
    format!("{:016x}", hash.finish())
}

/// Numbers kept by name in a file of the data folder.
fn table(paths: &Paths, file: &str) -> Json {
    let kept = fs::read_to_string(paths.data.join(file)).unwrap_or_default();
    Json::parse(&kept).unwrap_or_else(|| obj([]))
}

/// A number that cannot be saved is only worked out again, so this does not fail.
fn record(paths: &Paths, file: &str, name: &str, number: i64) {
    let mut all = table(paths, file);
    all.set(name, Json::Number(number.to_string()));
    let mut text = String::new();
    all.write(&mut text);
    let _ = fs::create_dir_all(&paths.data);
    let _ = put(&paths.data.join(file), &text);
}

fn recall(paths: &Paths, pair: &str) -> Option<i64> {
    match table(paths, ROOMS).get(pair) {
        Some(Json::Number(sixteenths)) => sixteenths.parse().ok(),
        _ => None,
    }
}

pub fn record_load(paths: &Paths, value: &Settings, started: Instant) {
    let loaded = format!("{}|{}", value.model, value.second);
    record(paths, LOADS, &loaded, started.elapsed().as_secs() as i64);
}

/// How many seconds the last successful load took, by "model|second model".
pub fn load_times(paths: &Paths) -> Json {
    table(paths, LOADS)
}

/// What a search leaves to remember: the size found, or zero for nothing larger. A try with
/// no answer says nothing about its size, so it never makes a zero.
fn worth_keeping(best: Option<i64>, unanswered: bool) -> Option<i64> {
    best.or((!unanswered).then_some(0))
}

/// The size `kept` from last time when it still fits, otherwise a new search. Zero is a pair
/// that got nothing larger, so it is not tried again.
fn search(kept: Option<i64>, mut fits: impl FnMut(i64) -> Result<bool>) -> Result<Option<i64>> {
    match kept {
        Some(0) => Ok(None),
        Some(sixteenths) if fits(sixteenths)? => Ok(Some(sixteenths)),
        _ => largest(fits),
    }
}

/// Two models share the card: hand the first one as much of it as leaves both loaded. How
/// much that is depends on the pair, so it is searched for once and then remembered; a try is
/// kept only with both loaded and more room than the one before.
fn make_room(paths: &Paths, value: &Settings, limit: Duration) -> Result<()> {
    let context = value.context;
    let plain = read(&paths.yaml)?;
    let mut most = room(paths);
    if most == 0 || !second_loaded(paths) || with_room(&plain, context)? == plain {
        return Ok(());
    }
    let asked = |sixteenths: i64| with_room(&plain, context * sixteenths / 16);
    let mut running = plain.clone();
    let key = pair(paths, &plain, value);
    let mut unanswered = false;
    let best = search(recall(paths, &key), |sixteenths| {
        running = asked(sixteenths)?;
        put(&paths.yaml, &running)?;
        restart_engine()?;
        let answer = wait_for_engine_within(paths, limit)?;
        unanswered |= answer.is_none();
        let fits = answer == Some(true) && second_loaded(paths) && room(paths) > most;
        if fits {
            most = room(paths);
        }
        Ok(fits)
    })?;
    if let Some(sixteenths) = worth_keeping(best, unanswered) {
        record(paths, ROOMS, &key, sixteenths);
    }
    let kept = match best {
        Some(sixteenths) => asked(sixteenths)?,
        None => plain.clone(),
    };
    if kept != running {
        put(&paths.yaml, &kept)?;
        restart_engine()?;
        if !wait_for_engine(paths)? {
            return Err("the model server did not come back".into());
        }
    }
    Ok(())
}

/// Give the first model the chat memory the owner chose. The engine counts some of what it is
/// asked for as other than chat, so a first try shows how much to add.
fn set_size(paths: &Paths, tokens: i64) -> Result<()> {
    let plain = read(&paths.yaml)?;
    if with_size(&plain, tokens)? == plain {
        return Err("chat memory: the settings file already sets flex by hand".into());
    }
    // The engine gives no less than one full chat, so a small first ask hides how much it
    // counts as other than chat: a second correction settles it.
    let mut asked = tokens;
    for _ in 0..3 {
        put(&paths.yaml, &with_size(&plain, asked)?)?;
        restart_engine()?;
        if !wait_for_engine(paths)? || !second_loaded(paths) {
            return Err(format!(
                "{tokens} tokens of chat memory do not fit with both models loaded"
            ));
        }
        // Within a hundredth is as close as the engine's own steps come.
        let short = tokens - room(paths);
        if short.abs() <= tokens / 100 {
            break;
        }
        asked = (asked + short).max(1);
    }
    Ok(())
}

fn restart_gateway() -> Result<()> {
    run_checked("systemctl", &["--user", "restart", GATEWAY_UNIT])
}

pub fn previous(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.previous", path.display()))
}

pub fn restart_engine() -> Result<()> {
    systemctl(&["reset-failed", ENGINE_UNIT])?;
    // A restart that failed leaves the old engine answering, which would pass for success.
    run_checked("systemctl", &["--user", "restart", ENGINE_UNIT])
}

/// Held while settings are applied; the system lets go of it if the helper dies.
pub fn apply_lock(paths: &Paths) -> Result<fs::File> {
    fs::File::create(paths.env.with_file_name("apply.lock")).map_err(|e| format!("lock: {e}"))
}

pub fn apply(paths: &Paths, args: &Json) -> Result<Json> {
    // A second apply waits its turn, so it never saves unproven files as the good ones.
    let lock = apply_lock(paths)?;
    lock.lock().map_err(|e| format!("lock: {e}"))?;
    if crate::settings::external(paths) {
        return Err("This server's model engine is not managed by Sarissio.".into());
    }
    if crate::sglang::used(paths) {
        return crate::sglang::apply(paths, args);
    }
    let old = settings(paths)?;
    // Asked for by a gateway client: it must not start an engine the owner stopped.
    if args.get("keep_stopped") == Some(&Json::Bool(true)) && service(ENGINE_UNIT)?.state == "inactive" {
        return Err("the model server is stopped".into());
    }
    let empty = obj([]);
    let value = checked(paths, &old, args.get("settings").unwrap_or(&empty))?;
    // No room is shared out for such a pair, so saying it was chosen would not be true.
    if value.room != 0 && value.room != old.room && hung(paths, &value) {
        return Err("chat memory: it cannot be chosen for these two models, which load one at a time".into());
    }
    // A rehearsal: the change is treated as failed, to see that the old settings come back.
    let rehearse = args.get("rehearse") == Some(&Json::Bool(true));
    // HTTPS alone restarts nothing, so it cuts no one off.
    let only_https = !rehearse
        && value != old
        && Settings {
            https: value.https,
            ..old.clone()
        } == value;
    if args.get("force") != Some(&Json::Bool(true)) && !only_https && busy(paths) > 0 {
        return Ok(obj([("busy", n(busy(paths)))]));
    }
    // What only the gateway reads leaves the engine running.
    let gateway_only = Settings {
        threshold: value.threshold,
        listen: value.listen.clone(),
        timeout: value.timeout,
        auth: value.auth,
        https: value.https,
        ..old.clone()
    };
    let engine_changed = rehearse || gateway_only != value;
    // A model change alone leaves the gateway running: it may be the one asking.
    let gateway_changed = value.threshold != old.threshold
        || value.listen != old.listen
        || value.timeout != old.timeout
        || value.auth != old.auth
        || value.context != old.context;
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
    // Whatever goes wrong from here, the old files come back and the services read them again.
    let done = put_in_place(
        paths,
        &old,
        &value,
        (engine_changed, gateway_changed),
        rehearse,
        &restore,
    );
    if done.is_err() {
        restore()?;
        if engine_changed {
            let _ = restart_engine();
        }
        if gateway_changed {
            let _ = restart_gateway();
        }
    }
    // The servers notice the certificate by themselves, so nothing restarts for it. A new
    // listen address needs one that names it.
    if done.as_ref().is_ok_and(|d| d.get("restored").is_none()) {
        if value.https && (!old.https || value.listen != old.listen) {
            certificate::make(paths, &value.listen)?;
        } else if old.https && !value.https {
            certificate::remove(paths)?;
        }
    }
    // Turning the key off retires ours: turning it on again makes a new one. Only once the
    // change has held, since going back would need the old key.
    if old.auth && !value.auth && done.as_ref().is_ok_and(|d| d.get("restored").is_none()) {
        let _ = fs::remove_file(key_file(paths));
    }
    done
}

/// A pair and the engine's version: a newer engine is tried as it is again.
fn pair_name(paths: &Paths, value: &Settings) -> String {
    let version = crate::update::radiance_version(paths).unwrap_or_default();
    format!("{}|{}|{version}", value.model, value.second)
}

/// Whether these two hung until the first was loaded ahead of the second.
fn hung(paths: &Paths, value: &Settings) -> bool {
    !value.second.is_empty() && table(paths, HANGS).get(&pair_name(paths, value)).is_some()
}

fn put_in_place(
    paths: &Paths,
    old: &Settings,
    value: &Settings,
    (engine_changed, gateway_changed): (bool, bool),
    rehearse: bool,
    restore: &dyn Fn() -> Result<()>,
) -> Result<Json> {
    write(paths, value)?;
    let mut lowered = None;
    if engine_changed {
        let mut started = Instant::now();
        let pair = pair_name(paths, value);
        let mut preload = hung(paths, value);
        // The room is worked out again below, for the models as they are now.
        let plain = |preload| {
            let text = preload_first(&without_room(&read(&paths.yaml)?), preload)?;
            put(&paths.yaml, &text)
        };
        plain(preload)?;
        let mut since = now();
        let mut restarted = Instant::now();
        restart_engine()?;
        let mut answer = if rehearse {
            Some(false)
        } else {
            wait_for_engine_within(paths, load_limit())?
        };
        // No answer and no crash: the engine can hang loading a large model after the second
        // one. Loading the first one ahead avoids it, at some cost in room, so only now.
        if answer.is_none() && !preload && !value.second.is_empty() {
            preload = true;
            plain(preload)?;
            since = now();
            // The load time kept is that of the load that worked.
            started = Instant::now();
            restarted = started;
            restart_engine()?;
            answer = wait_for_engine_within(paths, load_limit())?;
            if answer == Some(true) {
                record(paths, HANGS, &pair, 1);
            }
        }
        let mut up = answer == Some(true);
        // A new model that runs out of memory is tried again with less, before giving up.
        if !up && !rehearse && value.model != old.model {
            for (seqs, context) in smaller(value.seqs, value.context) {
                if !out_of_memory(since) {
                    break;
                }
                let less = Settings {
                    seqs,
                    context,
                    ..value.clone()
                };
                write(paths, &less)?;
                plain(preload)?;
                since = now();
                restarted = Instant::now();
                restart_engine()?;
                up = wait_for_engine(paths)?;
                if up {
                    lowered = Some(less);
                    break;
                }
            }
        }
        if !up {
            restore()?;
            restart_engine()?;
            let ok = Json::Bool(wait_for_engine(paths)?);
            return Ok(obj([
                ("restored", Json::Bool(true)),
                ("rehearsed", Json::Bool(rehearse)),
                ("ok", ok),
            ]));
        }
        let value = lowered.as_ref().unwrap_or(value);
        // The same models have just loaded in this long, so a try for more room that takes
        // far longer is stuck.
        let limit = (restarted.elapsed() * 3).max(Duration::from_secs(60)).min(load_limit());
        // On a card of its own the second model takes nothing from the first. A pair that
        // needed the first loaded ahead has no room to share out: the second comes when asked.
        if !value.second.is_empty() && value.split != "each" && !preload {
            if value.room > 0 {
                set_size(paths, value.room)?;
            } else if value.spare {
                make_room(paths, value, limit)?;
            }
        }
        // All of it, the search for room included: that is what the owner waits through.
        if !rehearse && lowered.is_none() {
            record_load(paths, value, started);
        }
    }
    // The gateway is told the context, so a shorter one restarts it too.
    let shorter = lowered.as_ref().is_some_and(|l| l.context != value.context);
    if gateway_changed || shorter {
        restart_gateway()?;
    }
    // Where agents connect, or how: make sure the gateway still answers there.
    if value.listen != old.listen || value.auth != old.auth {
        let answers = (0..15).any(|_| {
            std::thread::sleep(Duration::from_secs(1));
            gateway_status(paths, value).is_some()
        });
        if !answers {
            restore()?;
            let mut ok = true;
            if engine_changed {
                restart_engine()?;
                ok = wait_for_engine(paths)?;
            }
            restart_gateway()?;
            return Ok(obj([
                ("restored", Json::Bool(true)),
                ("gateway", Json::Bool(true)),
                ("ok", Json::Bool(ok)),
            ]));
        }
    }
    let ok = ("ok", Json::Bool(true));
    let restarted = ("restarted_engine", Json::Bool(engine_changed));
    Ok(match lowered {
        Some(less) => obj([ok, restarted, ("seqs", n(less.seqs)), ("context", n(less.context))]),
        None => obj([ok, restarted]),
    })
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether the engine said it ran out of memory since then.
fn out_of_memory(since: u64) -> bool {
    let since = format!("@{since}");
    let args = ["--user", "-u", ENGINE_UNIT, "--no-pager", "--since", &since];
    run("journalctl", &args).is_ok_and(|log| log.to_lowercase().contains("out of memory"))
}

/// What to try instead, in order: fewer agents first, then shorter chats.
fn smaller(seqs: i64, context: i64) -> Vec<(i64, i64)> {
    let mut tries = Vec::new();
    let mut fewer = seqs;
    for _ in 0..2 {
        if fewer > 8 {
            fewer = (fewer / 2).max(8);
            tries.push((fewer, context));
        }
    }
    let shorter = CONTEXTS.iter().rev().filter(|c| **c < context);
    for (i, c) in shorter.take(2).enumerate() {
        tries.push((if i == 0 { seqs } else { fewer }, *c));
    }
    tries
}

#[cfg(test)]
mod tests {
    #[test]
    fn fewer_agents_are_tried_before_shorter_chats() {
        assert_eq!(
            super::smaller(32, 524288),
            [(16, 524288), (8, 524288), (32, 262144), (8, 131072)]
        );
        assert_eq!(super::smaller(8, 65536), []);
    }

    #[test]
    fn a_size_found_before_is_tried_once() {
        let tried = |kept, limit| {
            let mut tries = Vec::new();
            let best = super::search(kept, |n| {
                tries.push(n);
                Ok(n <= limit)
            });
            (best.unwrap(), tries)
        };
        assert_eq!(tried(Some(20), 20), (Some(20), vec![20]));
        assert_eq!(tried(Some(0), 31), (None, vec![]));
        // It no longer fits: searched for again.
        assert_eq!(tried(Some(28), 20).0, Some(20));
        assert_eq!(tried(None, 20).1.len(), 4);
    }

    #[test]
    fn a_try_with_no_answer_is_not_remembered_as_nothing_larger() {
        assert_eq!(super::worth_keeping(Some(20), false), Some(20));
        assert_eq!(super::worth_keeping(Some(20), true), Some(20));
        assert_eq!(super::worth_keeping(None, false), Some(0));
        assert_eq!(super::worth_keeping(None, true), None);
    }

    #[test]
    fn sizes_are_remembered_by_pair() {
        let data = std::env::temp_dir().join(format!("sarissio-room-{}", std::process::id()));
        let paths = crate::paths::Paths {
            data: data.clone(),
            ..crate::paths::Paths::new()
        };
        assert_eq!(super::recall(&paths, "a"), None);
        super::record(&paths, super::ROOMS, "a", 20);
        super::record(&paths, super::ROOMS, "b", 0);
        assert_eq!(super::recall(&paths, "a"), Some(20));
        assert_eq!(super::recall(&paths, "b"), Some(0));
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn the_largest_size_that_fits_is_found_in_four_tries() {
        for limit in 16..32 {
            let mut tries = 0;
            let best = super::largest(|n| {
                tries += 1;
                Ok(n <= limit)
            });
            assert_eq!(best.unwrap(), (limit > 16).then_some(limit));
            assert_eq!(tries, 4);
        }
    }
}
