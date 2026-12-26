//! `sarissio open <agent>` starts an agent already pointed at your server, and
//! `sarissio config` remembers where that server is.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use sarissio_common::json::Json;
use sarissio_common::jv;

use crate::bench;
use crate::ui::{self, say, Paint};

const OPEN: &str = "usage: sarissio open AGENT [--model NAME] [--server url] [--ca file] [arguments for the agent]
       AGENT is claude, codex, opencode or aider";
const AGENTS: [&str; 4] = ["claude", "codex", "opencode", "aider"];
const CONFIG: &str = "usage: sarissio config                      show what is saved
       sarissio config set NAME VALUE       NAME is server, model, key, ca, app or history-key
       sarissio config unset NAME";
const NAMES: [&str; 6] = ["server", "model", "key", "ca", "app", "history-key"];

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

fn file() -> PathBuf {
    home().join(".config/sarissio/client.conf")
}

/// `name=value` lines; names this program does not know are dropped.
fn read(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(name, value)| NAMES.contains(name) && !value.is_empty())
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

pub(crate) fn saved() -> Vec<(String, String)> {
    read(&std::fs::read_to_string(file()).unwrap_or_default())
}

pub(crate) fn get(saved: &[(String, String)], name: &str) -> Option<String> {
    saved.iter().find(|s| s.0 == name).map(|s| s.1.clone())
}

/// Readable by its owner only: it may hold the key.
fn save(saved: &[(String, String)]) -> Result<(), String> {
    let file = file();
    let failed = |e: std::io::Error| format!("{}: {e}", file.display());
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    let text: String = saved.iter().map(|(n, v)| format!("{n}={v}\n")).collect();
    let _ = std::fs::remove_file(&file);
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)
        .map_err(failed)?;
    out.write_all(text.as_bytes()).map_err(failed)
}

pub(crate) fn remember(name: &str, value: &str) -> Result<(), String> {
    let mut saved = saved();
    if get(&saved, name).as_deref() == Some(value) {
        return Ok(());
    }
    saved.retain(|s| s.0 != name);
    saved.push((name.to_owned(), value.to_owned()));
    save(&saved)
}

/// The key from the environment, or the saved one.
pub(crate) fn key(saved: &[(String, String)]) -> Option<String> {
    let set = std::env::var("SARISSIO_API_KEY").ok().filter(|k| !k.trim().is_empty());
    set.or_else(|| get(saved, "key"))
}

pub fn config(args: &[String]) -> Result<(), String> {
    let mut saved = saved();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] | ["show"] => {
            let paint = Paint::out();
            say("");
            // What is not saved is found when it is needed, so show what that would be.
            let found = bench::find(
                get(&saved, "server").as_deref(),
                get(&saved, "ca").as_deref(),
                key(&saved).as_deref(),
            )
            .ok();
            let rows: Vec<(&str, String)> = NAMES
                .iter()
                .map(|name| {
                    let value = match get(&saved, name) {
                        Some(_) if name.ends_with("key") => "saved".to_owned(),
                        Some(value) => value,
                        None => {
                            let auto = found.as_ref().and_then(|f| match *name {
                                "server" => Some(f.url.clone()),
                                "model" if f.model == "sarissio" => Some("sarissio, the loaded model".into()),
                                "model" => Some(f.model.clone()),
                                "ca" => f.ca.as_ref().map(|c| c.display().to_string()),
                                _ => None,
                            });
                            match auto {
                                Some(auto) => format!("{auto}  {}", paint.dim("(automatic)")),
                                None => paint.dim("not set"),
                            }
                        }
                    };
                    (*name, value)
                })
                .collect();
            ui::rows(paint, 13, &rows);
            say(&format!(
                "\n  {}",
                paint.dim("change: sarissio config set <name> <value>")
            ));
            say(&format!("  {}\n", paint.dim(&format!("file:   {}", file().display()))));
            Ok(())
        }
        ["set", name, value] if NAMES.contains(&name) && !value.is_empty() && !value.contains(['\r', '\n']) => {
            saved.retain(|s| s.0 != name);
            saved.push((name.to_owned(), value.to_owned()));
            save(&saved)
        }
        ["unset", name] if NAMES.contains(&name) => {
            saved.retain(|s| s.0 != name);
            save(&saved)
        }
        _ => Err(CONFIG.into()),
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    let Some(agent) = args.first().filter(|a| AGENTS.contains(&a.as_str())) else {
        return Err(OPEN.into());
    };
    let saved = saved();
    let (mut url, mut model, mut ca) = (get(&saved, "server"), get(&saved, "model"), get(&saved, "ca"));
    let mut rest = Vec::new();
    let mut args = args[1..].iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().cloned().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--model" => model = Some(value()?),
            "--server" => url = Some(value()?),
            "--ca" => ca = Some(value()?),
            _ => rest.push(arg.clone()),
        }
    }
    let key = key(&saved);
    let server = bench::find(url.as_deref(), ca.as_deref(), key.as_deref())?;

    let model = model.unwrap_or(server.model);
    // To the error output, so that `open claude -p` prints the answer alone.
    let paint = Paint::err();
    eprintln!("  {} server  {}", paint.good("✓"), paint.dim(&server.url));
    let loaded = if model == "sarissio" {
        "  (the loaded model)"
    } else {
        ""
    };
    eprintln!("  {} model   {model}{}", paint.good("✓"), paint.dim(loaded));
    // Claude Code lists a gateway's models only behind this prefix. Given the same id, it
    // marks that line instead of adding one more.
    let listed = bench::read(&server.url, server.ca.as_deref(), key.as_deref(), "/v1/models").ok();
    // Only Claude Code is told the size: it assumes a million tokens for a name it does not
    // know, and would compact too late.
    let window = listed
        .as_deref()
        .filter(|_| agent == "claude")
        .and_then(|l| window(l, &model));
    let model = match &listed {
        Some(listed) if agent == "claude" && gateway_has(listed, &model) => format!("claude-sarissio-{model}"),
        _ => model,
    };
    let start = Start {
        url: server.url,
        model,
        window,
        key: key.map(|k| k.trim().to_owned()),
        bundle: server.ca.as_deref().and_then(bundle),
        ca: server.ca,
    };
    let mut command = start.command(agent, &rest);
    // Returns only when it could not start.
    Err(format!("{agent} did not start: {}. Is it installed?", command.exec()))
}

/// OpenCode 2 hands its work to a background service, which would not see these settings.
fn own_server_flag() -> bool {
    Command::new("opencode").arg("--help").output().is_ok_and(|out| {
        [out.stdout, out.stderr]
            .concat()
            .windows(12)
            .any(|w| w == b"--standalone")
    })
}

/// Whether a Sarissio gateway lists this model.
fn gateway_has(listed: &str, model: &str) -> bool {
    Json::parse(listed).is_some_and(|listed| {
        jv::list(&listed, "data")
            .iter()
            .any(|m| jv::text(m, "id") == model && jv::text(m, "owned_by") == "sarissio")
    })
}

/// The tokens `model` holds, as the server lists it.
fn window(listed: &str, model: &str) -> Option<u64> {
    let listed = Json::parse(listed)?;
    let entry = jv::list(&listed, "data").iter().find(|m| jv::text(m, "id") == model)?;
    match entry.get("context_length")? {
        Json::Number(tokens) => tokens.parse().ok(),
        _ => None,
    }
}

struct Start {
    url: String,
    model: String,
    window: Option<u64>,
    key: Option<String>,
    ca: Option<PathBuf>,
    bundle: Option<PathBuf>,
}

/// The system's certificates and `ca`, in one file.
fn bundle(ca: &Path) -> Option<PathBuf> {
    let system = [
        "/etc/pki/tls/certs/ca-bundle.crt",
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/ssl/cert.pem",
    ];
    let mut all = system.iter().find_map(|file| std::fs::read_to_string(file).ok())?;
    all.push('\n');
    all.push_str(&std::fs::read_to_string(ca).ok()?);
    let file = home().join(".config/sarissio/tls-bundle.pem");
    std::fs::create_dir_all(file.parent()?).ok()?;
    std::fs::write(&file, all).ok()?;
    Some(file)
}

impl Start {
    /// The agent, told where the server is for this run only: its own files are not changed.
    fn command(&self, agent: &str, rest: &[String]) -> Command {
        let mut command = Command::new(agent);
        // Without a key on the server any word will do, but the agents want one.
        let key = self.key.as_deref().unwrap_or("local");
        let base = format!("{}/v1", self.url);
        match agent {
            "claude" => {
                command
                    .env("ANTHROPIC_BASE_URL", &self.url)
                    .env("ANTHROPIC_AUTH_TOKEN", key)
                    .env("ANTHROPIC_MODEL", &self.model)
                    .env("CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY", "1")
                    .env_remove("ANTHROPIC_API_KEY");
                // A size the user set themselves stays.
                let set = "CLAUDE_CODE_MAX_CONTEXT_TOKENS";
                if let Some(window) = self.window.filter(|_| std::env::var_os(set).is_none()) {
                    command.env(set, window.to_string());
                }
            }
            "codex" => {
                for setting in self.codex(&base) {
                    command.arg("-c").arg(setting);
                }
                command.env("SARISSIO_API_KEY", key);
            }
            "opencode" => {
                if own_server_flag() {
                    command.arg("--standalone");
                }
                command.env("OPENCODE_CONFIG_CONTENT", self.opencode(&base, key));
            }
            // The key goes by the environment, where other users cannot read it.
            _ => {
                command
                    .env("OPENAI_API_BASE", &base)
                    .env("OPENAI_API_KEY", key)
                    .arg("--model")
                    .arg(format!("openai/{}", self.model));
            }
        }
        if let Some(ca) = &self.ca {
            // Node programs add this one to the certificates they already trust.
            command.env("NODE_EXTRA_CA_CERTS", ca);
        }
        // The others replace their whole list, so they get the system's with ours added: the
        // agent's own commands still reach the rest of the web.
        if let Some(bundle) = &self.bundle {
            if matches!(agent, "codex" | "aider") {
                for name in ["SSL_CERT_FILE", "REQUESTS_CA_BUNDLE"] {
                    command.env(name, bundle);
                }
            }
        }
        command.args(rest);
        command
    }

    /// Settings for Codex's `-c`, each a TOML value.
    fn codex(&self, base: &str) -> Vec<String> {
        // A JSON string is also a TOML string.
        let quoted = |text: &str| jv::out(&jv::s(text));
        vec![
            format!("model={}", quoted(&self.model)),
            "model_provider=\"sarissio\"".into(),
            // Newer Codex offers a web search tool the engine refuses.
            "web_search=\"disabled\"".into(),
            "model_providers.sarissio.name=\"Sarissio\"".into(),
            format!("model_providers.sarissio.base_url={}", quoted(base)),
            "model_providers.sarissio.wire_api=\"responses\"".into(),
            "model_providers.sarissio.env_key=\"SARISSIO_API_KEY\"".into(),
        ]
    }

    fn opencode(&self, base: &str, key: &str) -> String {
        let provider = jv::obj([
            ("npm", jv::s("@ai-sdk/openai-compatible")),
            ("name", jv::s("Sarissio")),
            ("options", jv::obj([("baseURL", jv::s(base)), ("apiKey", jv::s(key))])),
            ("models", Json::Object(vec![(self.model.clone(), jv::obj::<0>([]))])),
        ]);
        jv::out(&jv::obj([
            ("model", jv::s(format!("sarissio/{}", self.model))),
            ("provider", jv::obj([("sarissio", provider)])),
        ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_known_names() {
        let saved = read("server=https://a:1\nother=x\nkey=\nmodel=qwen4\n");
        assert_eq!(saved.len(), 2);
        assert_eq!(get(&saved, "model").as_deref(), Some("qwen4"));
    }

    #[test]
    fn knows_a_model_of_the_gateway() {
        let listed = r#"{"data":[{"id":"a","owned_by":"sarissio"},{"id":"b","owned_by":"other"}]}"#;
        assert!(gateway_has(listed, "a"));
        assert!(!gateway_has(listed, "b") && !gateway_has(listed, "c"));
        assert_eq!(
            window(r#"{"data":[{"id":"a","context_length":524288}]}"#, "a"),
            Some(524_288)
        );
        assert_eq!(window(listed, "a"), None);
    }

    #[test]
    fn each_agent_is_told_the_server_and_model() {
        let start = Start {
            url: "https://a:1".into(),
            model: "qwen4".into(),
            window: None,
            key: None,
            ca: None,
            bundle: None,
        };
        for agent in AGENTS {
            let command = start.command(agent, &["more".to_owned()]);
            let mut said: Vec<String> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
            assert_eq!(said.last().map(String::as_str), Some("more"), "{agent}");
            said.extend(
                command
                    .get_envs()
                    .filter_map(|(_, v)| Some(v?.to_string_lossy().into_owned())),
            );
            let all = said.join(" ");
            assert!(all.contains("https://a:1") && all.contains("qwen4"), "{agent}: {all}");
        }
    }
}
