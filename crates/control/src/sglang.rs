//! SGLang as the engine, on NVIDIA cards. `sglang.json` says so; the service is written from it,
//! and the models are folders, each with its `config.json`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sarissio_common::gpu;
use sarissio_common::install::{ENGINE_UNIT, GATEWAY_UNIT};
use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj, s};

use crate::apply::{previous, restart_engine};
use crate::certificate;
use crate::client::fetch;
use crate::engine::gateway_status;
use crate::keys::key_file;
use crate::paths::Paths;
use crate::settings::{network, settings, write_env, Settings, CONTEXTS};
use crate::system::{put, read, run, run_checked, service};
use crate::Result;

const QSA_PATCH: &str = include_str!("../../../deploy/sglang-qsa-patch.py");

/// The most requests at once that can be chosen.
const MOST: i64 = 64;

pub fn file(paths: &Paths) -> PathBuf {
    paths.env.with_file_name("sglang.json")
}

pub fn used(paths: &Paths) -> bool {
    file(paths).exists()
}

pub fn folder(paths: &Paths) -> PathBuf {
    paths.data.join("models")
}

/// The models there, by folder name, with the bytes of their files.
pub fn models(paths: &Paths) -> Vec<(String, u64)> {
    let mut found: Vec<(String, u64)> = fs::read_dir(folder(paths))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| plain(&e.file_name().to_string_lossy()) && e.path().join("config.json").is_file())
        .map(|e| {
            let files = fs::read_dir(e.path()).into_iter().flatten().flatten();
            let bytes = files.filter_map(|f| fs::metadata(f.path()).ok()).map(|m| m.len()).sum();
            (e.file_name().to_string_lossy().into_owned(), bytes)
        })
        .collect();
    found.sort();
    found
}

/// A name that is safe as one word of a command line in a service file.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['.', '-'])
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

pub struct Engine {
    /// The python that has SGLang installed.
    pub python: String,
    pub model: String,
    pub context: i64,
    pub seqs: i64,
    /// Percent of the card's memory; 0 leaves it to SGLang.
    pub share: i64,
    /// Cards the model is spread over.
    pub tp: i64,
    /// How finely the cache of tokens is kept: `fp8`, `bf16`, or empty for SGLang's choice.
    pub cache: String,
}

pub fn engine(paths: &Paths) -> Result<Engine> {
    engine_at(&file(paths))
}

/// The same, from a file that may have been set aside.
pub fn engine_at(path: &Path) -> Result<Engine> {
    let text = read(path)?;
    let json = Json::parse(&text).ok_or("sglang.json is not valid")?;
    let word = |key: &str| json.get(key).and_then(Json::as_str).map(str::to_owned);
    let number = |key: &str, or: i64| match json.get(key) {
        Some(Json::Number(n)) => n.parse().unwrap_or(or),
        _ => or,
    };
    Ok(Engine {
        python: word("python").ok_or("sglang.json names no python")?,
        model: word("model").ok_or("sglang.json names no model")?,
        context: number("context", 262_144),
        seqs: number("seqs", 8),
        share: number("share", 0),
        tp: number("tp", 1),
        cache: word("cache").unwrap_or_default(),
    })
}

pub fn save(paths: &Paths, engine: &Engine) -> Result<()> {
    write_at(&file(paths), engine)
}

/// Note which python has SGLang, keeping the other choices made before.
pub fn keep_python(path: &Path, python: &str) -> Result<()> {
    let mut engine = engine_at(path).unwrap_or(Engine {
        python: String::new(),
        model: String::new(),
        context: 262_144,
        seqs: 8,
        share: 0,
        tp: 1,
        cache: String::new(),
    });
    engine.python = python.to_owned();
    write_at(path, &engine)
}

fn write_at(path: &Path, engine: &Engine) -> Result<()> {
    let json = obj([
        ("python", s(engine.python.clone())),
        ("model", s(engine.model.clone())),
        ("context", n(engine.context)),
        ("seqs", n(engine.seqs)),
        ("share", n(engine.share)),
        ("tp", n(engine.tp)),
        ("cache", s(engine.cache.clone())),
    ]);
    let mut out = String::new();
    json.write(&mut out);
    put(path, &out)
}

/// The parsers that turn a model's text into thinking and tool calls; agents need both.
fn parsers(model_type: &str) -> &'static str {
    match model_type {
        t if t.starts_with("qwen4") => " --reasoning-parser qwen4 --tool-call-parser qwen3_coder",
        t if t.starts_with("qwen3_5") => " --reasoning-parser qwen3 --tool-call-parser qwen3_coder",
        t if t.starts_with("qwen3") => " --reasoning-parser qwen3 --tool-call-parser qwen",
        _ => "",
    }
}

/// What Qwen4 is started with: its large embedding table stays in system memory, and the
/// draft layer that comes in the same files guesses ahead, about doubling writing speed.
fn extras(card: &Json) -> String {
    let mut more = String::new();
    // SGLang's FlashAttention 3 package has x86_64 builds only, and an image encoder
    // asks for it while the server starts.
    if cfg!(target_arch = "aarch64") && card.get("vision_config").is_some() {
        more += " --mm-attention-backend sdpa";
    }
    let kind = card.get("model_type").and_then(Json::as_str).unwrap_or("");
    if !kind.starts_with("qwen4") {
        return more;
    }
    more += " --ple-offload-embedding";
    // Its recurrent layers can only take up a cached prompt where their state was saved. By
    // default that is a request's end, which the next turn of a chat often does not reach.
    more += " --hybrid-cache-checkpoints-level 3";
    if card.get("text_config").and_then(|t| t.get("mtp")).is_some() {
        more += " --speculative-algorithm NEXTN --speculative-num-steps 3 --speculative-eagle-topk 1 \
                 --speculative-num-draft-tokens 4";
    }
    more
}

/// The CUDA toolkit SGLang's environment brings. Qwen4 builds GPU code on the server that an
/// older system compiler cannot, so it is pointed at this one.
fn toolkit(python: &str) -> Option<String> {
    let venv = Path::new(python).parent()?.parent()?;
    fs::read_dir(venv.join("lib"))
        .ok()?
        .flatten()
        .map(|lib| lib.path().join("site-packages/nvidia/cu13"))
        .find(|home| home.join("bin/nvcc").is_file())
        .map(|home| home.display().to_string())
}

/// The service file. Code that comes with a model is never run.
/// The one length models are stretched past, and as far as it goes.
const TRAINED: i64 = 262_144;
const STRETCHED: i64 = 524_288;

/// SGLang's arguments for a context longer than the model was trained on: its own position
/// settings, scaled with `YaRN`, as the Qwen3.5 and 3.6 model notes describe. They come from a
/// downloaded file and are written into a service, so anything that could leave the quotes is
/// refused.
fn stretch(card: &Json, context: i64) -> Option<String> {
    let kind = card.get("model_type").and_then(Json::as_str)?;
    let Json::Object(fields) = card.get("text_config")?.get("rope_parameters")? else {
        return None;
    };
    if !kind.starts_with("qwen3_5") {
        return None;
    }
    let added = ["rope_type", "factor", "original_max_position_embeddings"];
    let mut fields: Vec<(String, Json)> = fields
        .iter()
        .filter(|f| !added.contains(&f.0.as_str()))
        .cloned()
        .collect();
    fields.push(("rope_type".into(), s("yarn")));
    fields.push((
        "factor".into(),
        Json::Number(format!("{:.1}", context as f64 / TRAINED as f64)),
    ));
    fields.push(("original_max_position_embeddings".into(), n(TRAINED)));
    let text = obj([("text_config", obj([("rope_parameters", Json::Object(fields))]))]);
    let mut out = String::new();
    text.write(&mut out);
    (!out.contains(['\'', '%', '$', '\\'])).then(|| format!(" --json-model-override-args '{out}'"))
}

/// The longest context a model can be served with: what it was trained on, or more when it
/// says how to stretch it.
pub fn longest(paths: &Paths, model: &str) -> i64 {
    let trained = limit(paths, model);
    let card = read(&folder(paths).join(model).join("config.json")).ok();
    let card = card.as_deref().and_then(Json::parse);
    if trained == TRAINED && card.is_some_and(|c| stretch(&c, STRETCHED).is_some()) {
        STRETCHED
    } else {
        trained
    }
}

fn unit(engine: &Engine, model: &str, model_type: &str, extra: &str, stretched: Option<&str>) -> String {
    let python = &engine.python;
    let bin = python.rsplit_once('/').map_or("", |p| p.0);
    let Engine {
        model: name,
        context,
        seqs,
        share,
        tp,
        cache,
        ..
    } = engine;
    let mut more = parsers(model_type).to_owned();
    more += extra;
    if *share > 0 {
        more += &format!(" --mem-fraction-static {:.2}", *share as f64 / 100.0);
    }
    if *tp > 1 {
        more += &format!(" --tp-size {tp}");
    }
    // SGLang reads an int8 cache on Huawei's cards only, so it is not offered.
    match cache.as_str() {
        "fp8" => more += " --kv-cache-dtype fp8_e4m3",
        "bf16" => more += " --kv-cache-dtype bf16",
        _ => {}
    }
    let mut env = "SGLANG_ENABLE_JIT_DEEPGEMM=0 HF_HUB_OFFLINE=1".to_owned();
    if model_type.starts_with("qwen4") {
        if let Some(home) = toolkit(python) {
            env += &format!(" CUDA_HOME={home}");
        }
    }
    if let Some(args) = stretched {
        env += " SGLANG_ALLOW_OVERWRITE_LONGER_CONTEXT_LEN=1";
        more += args;
    }
    format!(
        "[Unit]\nDescription=SGLang model server\nStartLimitIntervalSec=0\n\n[Service]\n\
         Environment=PATH={bin}:/usr/local/bin:/usr/bin:/bin\n\
         Environment={env}\n\
         ExecStart={python} -m sglang.launch_server --model-path {model} --served-model-name {name} \
         --host 127.0.0.1 --port 25603 --context-length {context} --max-running-requests {seqs}{more} --uvicorn-access-log-exclude-prefixes /metrics /stats /health /v1/models --enable-metrics --enable-cache-report --weight-loader-prefetch-checkpoints\n\
         Restart=on-failure\nRestartSec=10\n\n[Install]\nWantedBy=default.target\n"
    )
}

pub fn service_file() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    home.join(".config/systemd/user").join(format!("{ENGINE_UNIT}.service"))
}

/// The longest request the model was made for, from its `config.json`; 0 when it does not say.
pub fn limit(paths: &Paths, model: &str) -> i64 {
    let card = read(&folder(paths).join(model).join("config.json")).unwrap_or_default();
    let Some(card) = Json::parse(&card) else {
        return 0;
    };
    let named = |json: Option<&Json>| match json.and_then(|j| j.get("max_position_embeddings")) {
        Some(Json::Number(n)) => n.parse::<i64>().ok(),
        _ => None,
    };
    named(Some(&card))
        .or_else(|| named(card.get("text_config")))
        .unwrap_or(0)
}

/// The service file these settings ask for.
fn render(paths: &Paths, engine: &Engine) -> Result<String> {
    if !plain(&engine.model) {
        return Err("no such model".into());
    }
    let model = folder(paths).join(&engine.model);
    let card = read(&model.join("config.json"))?;
    let card = Json::parse(&card).ok_or("the model's config.json is not valid")?;
    let model_type = card.get("model_type").and_then(Json::as_str).unwrap_or("");
    let stretched = (engine.context > TRAINED)
        .then(|| stretch(&card, engine.context))
        .flatten();
    Ok(unit(
        engine,
        &model.display().to_string(),
        model_type,
        &extras(&card),
        stretched.as_deref(),
    ))
}

/// Write the service file from `sglang.json` and have systemd read it.
pub fn install(paths: &Paths) -> Result<()> {
    let engine = engine(paths)?;
    let text = render(paths, &engine)?;
    if text.contains("--reasoning-parser qwen4 ") {
        run_checked(&engine.python, &["-I", "-c", QSA_PATCH])?;
    }
    let target = service_file();
    fs::create_dir_all(target.parent().unwrap_or(&target)).map_err(|e| format!("service: {e}"))?;
    put(&target, &text)?;
    run_checked("systemctl", &["--user", "daemon-reload"])
}

/// Loaded, and answering a real question. The first one is slow: SGLang builds its kernels.
pub fn answers(paths: &Paths, model: &str) -> Result<bool> {
    let deadline = Instant::now() + Duration::from_secs(600);
    // A first start compiles for longer than that: wait while the compiler is at work.
    let most = deadline + Duration::from_secs(2700);
    let restarts = service(ENGINE_UNIT)?.restarts;
    let body = format!(r#"{{"model":"{model}","max_tokens":8,"messages":[{{"role":"user","content":"Say ready."}}]}}"#);
    while Instant::now() < deadline || (Instant::now() < most && crate::boot::compiling()) {
        let wait = Duration::from_secs(120);
        if fetch(&paths.engine, "/v1/chat/completions", Some(&body), wait).is_some_and(|r| r.get("choices").is_some()) {
            return Ok(true);
        }
        let now = service(ENGINE_UNIT)?;
        if now.state == "failed" || now.restarts != restarts {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_secs(3));
    }
    Ok(false)
}

/// Requests the gateway is passing on now: a restart would cut them off.
fn busy(paths: &Paths, value: &Settings) -> i64 {
    match gateway_status(paths, value).as_ref().and_then(|g| g.get("active")) {
        Some(Json::Array(active)) => active.len() as i64,
        _ => 0,
    }
}

/// The settings that apply here. The rest are Radiance's and stay as they are.
pub fn checked(paths: &Paths, old: &Settings, new: &Json) -> Result<Settings> {
    let mut value = old.clone();
    let number = |key: &str, keep: i64| match new.get(key) {
        None => Ok(keep),
        Some(Json::Number(n)) => n.parse::<i64>().map_err(|_| format!("{key}: a whole number")),
        Some(_) => Err(format!("{key}: a whole number")),
    };
    value.seqs = number("seqs", old.seqs)?;
    if !(1..=MOST).contains(&value.seqs) {
        return Err(format!("agents at once: 1 to {MOST}"));
    }
    value.context = number("context", old.context)?;
    if !CONTEXTS.contains(&value.context) {
        return Err(format!("context: {}", CONTEXTS.map(|c| c.to_string()).join(", ")));
    }
    value.share = number("share", old.share)?;
    if value.share != 0 && !(50..=95).contains(&value.share) {
        return Err("share of GPU memory: 50 to 95 percent, or 0 for automatic".into());
    }
    value.tp = number("tp", old.tp)?;
    if value.tp != old.tp && !(value.tp >= 1 && value.tp.count_ones() == 1 && value.tp as usize <= gpu::count().max(1))
    {
        return Err("cards for the model: 1, 2, 4 or 8, no more than this server has".into());
    }
    if let Some(cache) = new.get("cache") {
        value.cache = cache.as_str().unwrap_or("?").to_owned();
        if !["", "fp8", "bf16"].contains(&value.cache.as_str()) {
            return Err("cache precision: FP8, bf16, or automatic".into());
        }
    }
    if let Some(model) = new.get("model") {
        value.model = model.as_str().unwrap_or("").to_owned();
    }
    if !models(paths).iter().any(|m| m.0 == value.model) {
        return Err("no such model".into());
    }
    let most = longest(paths, &value.model);
    if most > 0 && value.context > most {
        // A smaller model just chosen: its own limit, not a refusal.
        if value.model != old.model && new.get("context").is_none() {
            value.context = CONTEXTS.into_iter().rfind(|c| *c <= most).unwrap_or(CONTEXTS[0]);
        } else {
            return Err(format!("this model takes requests of at most {most} tokens"));
        }
    }
    if let Some(Json::Number(n)) = new.get("threshold") {
        value.threshold = n.parse().map_err(|_| "cleanup threshold: 0.2 to 1")?;
    }
    if !(0.2..=1.0).contains(&value.threshold) {
        return Err("cleanup threshold: 0.2 to 1".into());
    }
    network(old, new, &mut value)?;
    Ok(value)
}

fn engine_for(value: &Settings, python: String) -> Engine {
    Engine {
        python,
        model: value.model.clone(),
        context: value.context,
        seqs: value.seqs,
        share: value.share,
        tp: value.tp,
        cache: value.cache.clone(),
    }
}

/// Change the settings, and put the old ones back if the model does not answer.
pub fn apply(paths: &Paths, args: &Json) -> Result<Json> {
    let old = settings(paths)?;
    let empty = obj([]);
    let value = checked(paths, &old, args.get("settings").unwrap_or(&empty))?;
    change(paths, args, &old, &value, engine(paths)?.python)
}

/// Run the same model with the SGLang installed for this python.
pub fn switch(paths: &Paths, python: String) -> Result<Json> {
    let old = settings(paths)?;
    change(paths, &obj([]), &old, &old, python)
}

fn change(paths: &Paths, args: &Json, old: &Settings, value: &Settings, python: String) -> Result<Json> {
    // Asked for by a gateway client: it must not start an engine the owner stopped.
    if args.get("keep_stopped") == Some(&Json::Bool(true)) && service(ENGINE_UNIT)?.state == "inactive" {
        return Err("the model server is stopped".into());
    }
    let rehearse = args.get("rehearse") == Some(&Json::Bool(true));
    let next = engine_for(value, python);
    // Also when this version of Sarissio writes the service differently.
    let engine_changed = rehearse || read(&service_file()).ok() != Some(render(paths, &next)?);
    let listening = value.listen != old.listen || value.auth != old.auth;
    let gateway_changed =
        listening || value.threshold != old.threshold || value.context != old.context || value.timeout != old.timeout;
    let only_https = !engine_changed && !gateway_changed;
    if args.get("force") != Some(&Json::Bool(true)) && !only_https && busy(paths, old) > 0 {
        return Ok(obj([("busy", n(busy(paths, old)))]));
    }
    let files = [file(paths), paths.env.clone()];
    for path in &files {
        fs::copy(path, previous(path)).map_err(|e| format!("backup: {e}"))?;
    }
    let restore = || -> Result<()> {
        for path in &files {
            fs::copy(previous(path), path).map_err(|e| format!("restore: {e}"))?;
        }
        install(paths)
    };
    let restart_gateway = || run_checked("systemctl", &["--user", "restart", GATEWAY_UNIT]);
    let started = Instant::now();
    let put_in_place = || -> Result<bool> {
        save(paths, &next)?;
        write_env(paths, value)?;
        if engine_changed {
            install(paths)?;
            restart_engine()?;
            if rehearse || !answers(paths, &value.model)? {
                return Ok(false);
            }
        }
        if gateway_changed {
            restart_gateway()?;
        }
        if listening {
            let there = (0..15).any(|_| {
                std::thread::sleep(Duration::from_secs(1));
                gateway_status(paths, value).is_some()
            });
            return Ok(there);
        }
        Ok(true)
    };
    match put_in_place() {
        Ok(true) => {
            if engine_changed {
                crate::apply::record_load(paths, value, started);
            }
            if value.https && (!old.https || value.listen != old.listen) {
                certificate::make(paths, &value.listen)?;
            } else if old.https && !value.https {
                certificate::remove(paths)?;
            }
            if old.auth && !value.auth {
                let _ = fs::remove_file(key_file(paths));
            }
            Ok(obj([
                ("ok", Json::Bool(true)),
                ("restarted_engine", Json::Bool(engine_changed)),
            ]))
        }
        done => {
            restore()?;
            if engine_changed {
                restart_engine()?;
            }
            if gateway_changed {
                let _ = restart_gateway();
            }
            done?;
            Ok(obj([
                ("restored", Json::Bool(true)),
                ("rehearsed", Json::Bool(rehearse)),
                ("ok", Json::Bool(answers(paths, &old.model)?)),
            ]))
        }
    }
}

/// The version of SGLang the engine runs.
pub fn version(paths: &Paths) -> Option<String> {
    version_of(&engine(paths).ok()?.python)
}

pub fn version_of(python: &str) -> Option<String> {
    let said = run(
        python,
        &[
            "-I",
            "-c",
            "from importlib.metadata import version; print(version('sglang'))",
        ],
    )
    .ok()?;
    let said = said.trim();
    (!said.is_empty()).then(|| said.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_starts_the_chosen_model_without_its_code() {
        let engine = Engine {
            python: "/opt/v/bin/python".into(),
            model: "Qwen3.6-35B".into(),
            context: 131_072,
            seqs: 4,
            share: 80,
            tp: 2,
            cache: "bf16".into(),
        };
        let text = unit(&engine, "/m/Qwen3.6-35B", "qwen3_5_moe", "", None);
        assert!(text.contains("ExecStart=/opt/v/bin/python -m sglang.launch_server --model-path /m/Qwen3.6-35B "));
        assert!(text.contains("--context-length 131072 --max-running-requests 4 --reasoning-parser qwen3"));
        assert!(text.contains("--mem-fraction-static 0.80 --tp-size 2 --kv-cache-dtype bf16"));
        assert!(text.contains("PATH=/opt/v/bin:") && !text.contains("trust"));
    }

    #[test]
    fn qwen4_is_started_with_its_draft_layer() {
        let card = Json::parse(r#"{"model_type":"qwen4_moe","text_config":{"mtp":{"num_hidden_layers":1}}}"#).unwrap();
        let args = extras(&card);
        assert!(
            args.contains("--ple-offload-embedding")
                && args.contains("--hybrid-cache-checkpoints-level 3")
                && args.contains("--speculative-algorithm NEXTN")
        );
        assert!(parsers("qwen4_moe").contains("--reasoning-parser qwen4"));
        let other = Json::parse(r#"{"model_type":"qwen3_5_moe"}"#).unwrap();
        assert!(extras(&other).is_empty());
        let sees = Json::parse(r#"{"model_type":"qwen3_5_moe","vision_config":{}}"#).unwrap();
        assert_eq!(
            extras(&sees).contains("--mm-attention-backend sdpa"),
            cfg!(target_arch = "aarch64")
        );
    }

    #[test]
    fn a_model_name_cannot_add_to_the_command() {
        assert!(plain("Qwen3.6-35B-A3B-FP8"));
        for name in ["", "../x", "a b", "a\nExecStart=x", "-x", "a;b"] {
            assert!(!plain(name), "{name}");
        }
    }

    #[test]
    fn a_longer_context_uses_the_models_own_positions() {
        let card = Json::parse(r#"{"model_type":"qwen3_5_moe","text_config":{"rope_parameters":{"rope_type":"default","rope_theta":10000000}}}"#).unwrap();
        let args = stretch(&card, STRETCHED).unwrap();
        assert!(
            args.contains(r#""rope_theta":10000000"#)
                && args.contains(r#""rope_type":"yarn""#)
                && args.contains(r#""factor":2.0"#)
        );
        let odd = Json::parse(
            r#"{"model_type":"qwen3_5_moe","text_config":{"rope_parameters":{"x":"' --trust-remote-code"}}}"#,
        )
        .unwrap();
        assert!(stretch(&odd, STRETCHED).is_none());
    }
}
