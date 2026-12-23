//! `apply`: change the settings, and put the old ones back if the server does not work.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::keys::key_file;
use sarissio_common::install::{ENGINE_UNIT, GATEWAY_UNIT};
use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj};

use crate::client::fetch;
use crate::engine::{busy, engine_stats, gateway_status};
use crate::paths::Paths;
use crate::settings::{checked, settings, write, Settings};
use crate::system::{run_checked, service, systemctl};
use crate::Result;

/// The engine is up and answers a real question.
pub fn wait_for_engine(paths: &Paths) -> Result<bool> {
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
    let old = settings(paths)?;
    // Asked for by a gateway client: it must not start an engine the owner stopped.
    if args.get("keep_stopped") == Some(&Json::Bool(true)) && service(ENGINE_UNIT)?.state == "inactive" {
        return Err("the model server is stopped".into());
    }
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
    // Turning the key off retires ours: turning it on again makes a new one. Only once the
    // change has held, since going back would need the old key.
    if old.auth && !value.auth && done.as_ref().is_ok_and(|d| d.get("restored").is_none()) {
        let _ = fs::remove_file(key_file(paths));
    }
    done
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
    if gateway_changed {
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
    Ok(obj([
        ("ok", Json::Bool(true)),
        ("restarted_engine", Json::Bool(engine_changed)),
    ]))
}
