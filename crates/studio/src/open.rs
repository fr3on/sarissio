//! `sarissio open claude` starts an agent already pointed at your server, and
//! `sarissio config` remembers where that server is.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

use crate::bench;

const OPEN: &str = "usage: sarissio open claude [--model NAME] [--server url] [--ca file] [arguments for claude]";
const CONFIG: &str = "usage: sarissio config                      show what is saved
       sarissio config set NAME VALUE       NAME is server, model, key or ca
       sarissio config unset NAME";
const NAMES: [&str; 4] = ["server", "model", "key", "ca"];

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

fn saved() -> Vec<(String, String)> {
    read(&std::fs::read_to_string(file()).unwrap_or_default())
}

fn get(saved: &[(String, String)], name: &str) -> Option<String> {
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

pub fn config(args: &[String]) -> Result<(), String> {
    let mut saved = saved();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] | ["show"] => {
            for (name, value) in &saved {
                let value = if name == "key" { "(saved)" } else { value };
                println!("{name}={value}");
            }
            println!("# {}", file().display());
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
    if args.first().map(String::as_str) != Some("claude") {
        return Err(OPEN.into());
    }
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
    let key = std::env::var("SARISSIO_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
        .or_else(|| get(&saved, "key"));
    let server = bench::find(url.as_deref(), ca.as_deref(), key.as_deref())?;

    let mut claude = Command::new("claude");
    claude
        .args(rest)
        .env("ANTHROPIC_BASE_URL", &server.url)
        // Without a key on the server any word will do, but Claude Code wants one.
        .env("ANTHROPIC_AUTH_TOKEN", key.as_deref().map_or("local", str::trim))
        .env("ANTHROPIC_MODEL", model.unwrap_or(server.model))
        .env("CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY", "1")
        .env_remove("ANTHROPIC_API_KEY");
    if let Some(ca) = server.ca {
        claude.env("NODE_EXTRA_CA_CERTS", ca);
    }
    // Returns only when it could not start.
    Err(format!(
        "claude did not start: {}. Is Claude Code installed?",
        claude.exec()
    ))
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
}
