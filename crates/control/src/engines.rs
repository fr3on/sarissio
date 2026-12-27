//! `engines`: which model servers this machine can run, and changing from one to another.
//!
//! Both run under the same service name and port, so everything else stays as it is. The one
//! that is not in use keeps its files: Radiance its service, SGLang its `sglang.json`.

use std::fs;
use std::path::PathBuf;

use sarissio_common::gpu;
use sarissio_common::install::{ENGINE_UNIT, GATEWAY_UNIT};
use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj, s};

use crate::apply::{apply_lock, restart_engine, wait_for_engine};
use crate::engine::busy;
use crate::paths::Paths;
use crate::settings::{settings, write_env, CONTEXTS};
use crate::sglang;
use crate::system::{put, run_checked, service};
use crate::Result;

const RADIANCE_UNIT: &str = include_str!("../../../deploy/sarissio-engine.service");

fn units() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/systemd/user")
}

/// Where Radiance's service waits while SGLang has its name.
fn shelf(paths: &Paths) -> PathBuf {
    paths.data.join("engines/radiance")
}

/// SGLang's settings while it is not in use.
pub fn set_aside(paths: &Paths) -> PathBuf {
    PathBuf::from(format!("{}.off", sglang::file(paths).display()))
}

/// The folder Sarissio installs SGLang versions into; only these are ever removed.
fn installs(paths: &Paths) -> PathBuf {
    paths.data.join("sglang")
}

fn radiance_built(paths: &Paths) -> bool {
    paths.engine_dir.join("radiance/build/bin/radiance").is_file() || paths.data.join("radiance-active").is_file()
}

fn in_use(paths: &Paths) -> &'static str {
    if sglang::used(paths) {
        "sglang"
    } else if paths.yaml.exists() {
        "radiance"
    } else {
        ""
    }
}

fn list(paths: &Paths) -> Result<Json> {
    let current = in_use(paths);
    let nvidia = !gpu::nvidia().is_empty();
    let amd = gpu::amd().is_some();
    let kept = if current == "sglang" {
        sglang::file(paths)
    } else {
        set_aside(paths)
    };
    let installed = sglang::engine_at(&kept)
        .ok()
        .filter(|e| PathBuf::from(&e.python).is_file());
    let version = installed.as_ref().and_then(|e| sglang::version_of(&e.python));
    let has_models = !sglang::models(paths).is_empty();
    let why = |card: bool, make: &str| (!card).then(|| format!("Needs {make} card."));
    let radiance_why = why(amd, "an AMD").or_else(|| {
        if !radiance_built(paths) {
            Some("Not installed. Build it, then run install.sh on the server.".into())
        } else if !paths.yaml.exists() {
            Some("Run install.sh on the server to set it up.".into())
        } else {
            None
        }
    });
    let sglang_why = why(nvidia, "an NVIDIA")
        .or_else(|| (installed.is_some() && !has_models).then(|| "Put a model in the models folder to use it.".into()));
    let row = |id: &str, name: &str, card: bool, there: bool, version: Option<String>, note: Option<String>| {
        let used = current == id;
        obj([
            ("id", s(id)),
            ("name", s(name)),
            ("installed", Json::Bool(there)),
            ("version", version.map_or(Json::Null, s)),
            ("inUse", Json::Bool(used)),
            ("canInstall", Json::Bool(id == "sglang" && card && !there)),
            ("canUse", Json::Bool(card && there && !used && note.is_none())),
            (
                "canRemove",
                Json::Bool(id == "sglang" && !used && installs(paths).is_dir()),
            ),
            ("note", note.map_or(Json::Null, s)),
        ])
    };
    let models = sglang::models(paths).into_iter().map(|(name, bytes)| {
        let config = std::fs::read_to_string(crate::sglang::folder(paths).join(&name).join("config.json")).ok();
        let config = config.as_deref().and_then(Json::parse);
        let fit = crate::fit::of(config.as_ref(), bytes);
        obj([("name", s(name)), ("bytes", n(bytes)), ("fit", fit)])
    });
    Ok(obj([
        ("models", Json::Array(models.collect())),
        (
            "engines",
            Json::Array(vec![
                row(
                    "radiance",
                    "Radiance",
                    amd,
                    radiance_built(paths),
                    crate::update::radiance_version(paths),
                    radiance_why,
                ),
                row("sglang", "SGLang", nvidia, installed.is_some(), version, sglang_why),
            ]),
        ),
    ]))
}

/// Move Radiance's service, and what an update put beside it, out of the way or back.
fn move_radiance(paths: &Paths, away: bool) -> Result<()> {
    let names = [format!("{ENGINE_UNIT}.service"), format!("{ENGINE_UNIT}.service.d")];
    let (from, to) = if away {
        (units(), shelf(paths))
    } else {
        (shelf(paths), units())
    };
    fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
    for name in names {
        let source = from.join(&name);
        if source.exists() {
            let target = to.join(&name);
            if target.is_dir() {
                fs::remove_dir_all(&target).map_err(|e| format!("{}: {e}", target.display()))?;
            }
            fs::rename(&source, &target).map_err(|e| format!("{}: {e}", source.display()))?;
        }
    }
    Ok(())
}

fn to_sglang(paths: &Paths, model: Option<&str>) -> Result<()> {
    let mut engine = sglang::engine_at(&set_aside(paths))?;
    let found = sglang::models(paths);
    if let Some(model) = model {
        if !found.iter().any(|m| m.0 == model) {
            return Err("No such model in the models folder.".into());
        }
        engine.model = model.to_owned();
    }
    if !found.iter().any(|m| m.0 == engine.model) {
        engine.model = found
            .first()
            .ok_or("Put a model in the models folder first.")?
            .0
            .clone();
    }
    let most = sglang::longest(paths, &engine.model);
    if most > 0 && engine.context > most {
        engine.context = CONTEXTS.into_iter().rfind(|c| *c <= most).unwrap_or(CONTEXTS[0]);
    }
    move_radiance(paths, true)?;
    sglang::save(paths, &engine)?;
    sglang::install(paths)
}

fn to_radiance(paths: &Paths) -> Result<()> {
    fs::rename(sglang::file(paths), set_aside(paths)).map_err(|e| format!("sglang.json: {e}"))?;
    let unit = units().join(format!("{ENGINE_UNIT}.service"));
    fs::remove_file(&unit).map_err(|e| format!("{}: {e}", unit.display()))?;
    move_radiance(paths, false)?;
    if !unit.exists() {
        put(&unit, RADIANCE_UNIT)?;
    }
    run_checked("systemctl", &["--user", "daemon-reload"])
}

fn switch_to(paths: &Paths, id: &str, model: Option<&str>) -> Result<()> {
    if id == "sglang" {
        to_sglang(paths, model)
    } else {
        to_radiance(paths)
    }
}

/// The settings now in force are the ones the gateway is told; then the model is started.
fn start(paths: &Paths, id: &str) -> Result<bool> {
    write_env(paths, &settings(paths)?)?;
    restart_engine()?;
    let up = if id == "sglang" {
        sglang::answers(paths, &sglang::engine(paths)?.model)?
    } else {
        wait_for_engine(paths)?
    };
    if up {
        run_checked("systemctl", &["--user", "restart", GATEWAY_UNIT])?;
    }
    Ok(up)
}

fn use_engine(paths: &Paths, args: &Json) -> Result<Json> {
    let id = args.get("engine").and_then(Json::as_str).unwrap_or_default();
    let current = in_use(paths);
    let listed = list(paths)?;
    let Some(Json::Array(rows)) = listed.get("engines") else {
        return Err("cannot list the engines".into());
    };
    let row = rows.iter().find(|r| r.get("id").and_then(Json::as_str) == Some(id));
    let row = row.ok_or("no such engine")?;
    if row.get("canUse") != Some(&Json::Bool(true)) {
        return Err(row
            .get("note")
            .and_then(Json::as_str)
            .unwrap_or("That engine cannot be used now.")
            .to_owned());
    }
    let lock = apply_lock(paths)?;
    lock.lock().map_err(|e| format!("lock: {e}"))?;
    if args.get("force") != Some(&Json::Bool(true)) && busy(paths) > 0 {
        return Ok(obj([("busy", n(busy(paths)))]));
    }
    let stopped = service(ENGINE_UNIT)?.state == "inactive";
    let env = fs::read_to_string(&paths.env).map_err(|e| format!("gateway settings: {e}"))?;
    let model = args.get("model").and_then(Json::as_str);
    let done = switch_to(paths, id, model).and_then(|()| start(paths, id));
    if matches!(done, Ok(true)) {
        return Ok(obj([("ok", Json::Bool(true))]));
    }
    // Back to what ran before, whatever got in the way.
    if in_use(paths) == id && !current.is_empty() {
        switch_to(paths, current, None)?;
    }
    put(&paths.env, &env)?;
    let ok = if stopped || current.is_empty() {
        true
    } else {
        start(paths, current)?
    };
    done?;
    Ok(obj([("restored", Json::Bool(true)), ("ok", Json::Bool(ok))]))
}

/// Forget SGLang and delete what Sarissio installed of it; one installed by hand stays.
fn remove(paths: &Paths, args: &Json) -> Result<Json> {
    if args.get("engine").and_then(Json::as_str) != Some("sglang") {
        return Err("Only SGLang can be removed from the app.".into());
    }
    if sglang::used(paths) {
        return Err("SGLang is in use. Switch to another engine first.".into());
    }
    let folder = installs(paths);
    if folder.is_dir() {
        fs::remove_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    let kept = set_aside(paths);
    let gone = sglang::engine_at(&kept).is_ok_and(|e| !PathBuf::from(e.python).is_file());
    if gone {
        fs::remove_file(&kept).map_err(|e| format!("{}: {e}", kept.display()))?;
    }
    Ok(obj([("ok", Json::Bool(true))]))
}

pub fn engines(paths: &Paths, args: &Json) -> Result<Json> {
    match args.get("do").and_then(Json::as_str).unwrap_or("list") {
        "list" => list(paths),
        "use" => use_engine(paths, args),
        "install" => {
            if gpu::nvidia().is_empty() {
                return Err("SGLang needs an NVIDIA card.".into());
            }
            crate::update::install_sglang(paths)
        }
        "remove" => remove(paths, args),
        _ => Err("unknown action".into()),
    }
}
