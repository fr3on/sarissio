//! `sarissio pull` and `sarissio show`: the models, from the server's terminal.
//!
//! The control helper does the work, as it does for the web app: it asks Hugging Face for the
//! address and checksum, uses the saved token, and downloads in a unit of its own.

use crate::ui::{say, Paint};
use std::io::{IsTerminal, Write};
use std::thread::sleep;
use std::time::{Duration, Instant};

use sarissio_common::install::HELPER;
use sarissio_common::jv::{self, list, obj, s, text, Json};

use crate::studio::Remote;

/// A name as typed, a repository or a file, without what tells them apart only in form.
fn key(name: &str) -> String {
    let name = name.to_ascii_lowercase();
    let name = name.strip_prefix("sarissio/").unwrap_or(&name);
    let name = name.strip_suffix(".rad").unwrap_or(name);
    name.strip_suffix("-rad").unwrap_or(name).to_owned()
}

/// One name for a model on either card: a build for NVIDIA also answers to it without the
/// quantization's name.
fn folder_key(repo: &str) -> String {
    let name = key(repo);
    let short = ["-w4a16", "-awq", "-fp8"].iter().find_map(|end| name.strip_suffix(end));
    short.map_or_else(|| name.clone(), str::to_owned)
}

fn num(value: &Json, key: &str) -> f64 {
    match value.get(key) {
        Some(Json::Number(n)) => n.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn gb(bytes: f64) -> String {
    format!("{:.1} GB", bytes / 1e9)
}

fn hub(args: &Json) -> Result<Json, String> {
    helper("hub", Some(args))
}

fn helper(action: &str, args: Option<&Json>) -> Result<Json, String> {
    let home = std::env::var("HOME").unwrap_or_default();
    if !std::path::Path::new(&home).join(HELPER).exists() {
        return Err("Run this on the server, where Sarissio is installed.".into());
    }
    let answer = Remote::here().call(action, args);
    match text(&answer, "error") {
        "" => Ok(answer),
        error => Err(error.to_owned()),
    }
}

fn ask(what: &str) -> Result<Json, String> {
    hub(&obj([("do", s(what))]))
}

fn table(models: &[Json]) {
    say(&format!(
        "\n  {}",
        Paint::out().dim(&format!("{:<34} {:>9}  On this server", "Model", "Size"))
    ));
    for model in models {
        let name = key(text(model, "repo"));
        let here = if jv::truthy(model.get("installed")) {
            "yes"
        } else {
            "no"
        };
        say(&format!("  {name:<34} {:>9}  {here}", gb(num(model, "bytes"))));
    }
    say(&format!(
        "\n  {}\n",
        Paint::out().dim("download one: sarissio pull <model>")
    ));
}

pub fn run(args: &[String]) -> Result<(), String> {
    if args.len() > 1 || args.first().is_some_and(|a| a.starts_with('-')) {
        return Err("usage: sarissio pull [model]     without a model: list them".into());
    }
    let published = ask("list")?;
    let models = list(&published, "models");
    // Models for NVIDIA cards are whole folders, listed apart. They do not run on any other card,
    // so elsewhere they are neither listed nor downloaded.
    let here = sarissio_common::gpu::nvidia_only();
    let folders = ask("nvidia");
    let folders = folders.as_ref().map_or(&[][..], |f| list(f, "models"));
    let Some(wanted) = args.first() else {
        let folders = if here { folders } else { &[] };
        table(&[models, folders].concat());
        return Ok(());
    };
    if let Some(model) = find_folder(folders, wanted) {
        if !here {
            return Err(format!("{wanted} is for NVIDIA cards and does not run on this server."));
        }
        return folder(model);
    }
    let found: Vec<&Json> = models
        .iter()
        .filter(|m| key(text(m, "repo")) == key(wanted) || key(text(m, "file")) == key(wanted))
        .collect();
    let model = match found[..] {
        [one] => one,
        [] => return Err(format!("No model called {wanted}. `sarissio pull` lists them.")),
        _ => {
            let files: Vec<&str> = found.iter().map(|m| text(m, "file")).collect();
            return Err(format!("{wanted} has several files; name one: {}", files.join(", ")));
        }
    };
    let file = text(model, "file");
    let start = obj([
        ("do", s("download")),
        ("repo", s(text(model, "repo"))),
        ("file", s(file)),
    ]);
    fetch(model, file, &start)
}

/// The NVIDIA model called this: by its full name, or on an NVIDIA server by the short one.
fn find_folder<'a>(folders: &'a [Json], wanted: &str) -> Option<&'a Json> {
    let here = sarissio_common::gpu::nvidia_only();
    let full = folders.iter().find(|m| key(text(m, "repo")) == key(wanted));
    full.or_else(|| {
        folders
            .iter()
            .find(|m| here && folder_key(text(m, "repo")) == key(wanted))
    })
}

fn show_folder(model: &Json) {
    let repo = text(model, "repo");
    let row = |name: &str, value: &str| say(&format!("    {}  {value}", Paint::out().dim(&format!("{name:<12}"))));
    row("Model", repo.split_once('/').map_or(repo, |r| r.1));
    row("Page", &format!("https://huggingface.co/{repo}"));
    row("Size", &gb(num(model, "bytes")));
    let here = sarissio_common::gpu::nvidia_only();
    row(
        "Runs on",
        if here {
            "this server"
        } else {
            "NVIDIA cards only, not this server"
        },
    );
    row(
        "On server",
        if jv::truthy(model.get("installed")) {
            "yes"
        } else {
            "no"
        },
    );
}

/// A model for NVIDIA cards: every file of its repository, into the models folder.
fn folder(model: &Json) -> Result<(), String> {
    let repo = text(model, "repo");
    let name = repo.split_once('/').map_or(repo, |r| r.1);
    fetch(model, name, &obj([("do", s("download-model")), ("repo", s(repo))]))
}

/// Start a download, or join the one already running for this, and wait for it.
fn fetch(model: &Json, file: &str, start: &Json) -> Result<(), String> {
    if jv::truthy(model.get("installed")) {
        println!("{file} is already on the server.");
        return Ok(());
    }
    let now = ask("state")?;
    if text(&now, "state") != "running" {
        hub(start)?;
    } else if text(&now, "file") != file {
        return Err(format!("{} is downloading; one at a time.", text(&now, "file")));
    }
    println!("Downloading {file}. Ctrl-C leaves it running; run this again to watch it.");
    follow()?;
    println!("Saved and checked. Load it from the Models page.");
    Ok(())
}

/// `sarissio show`: what is known about a model; without one, the model in use.
pub fn show(args: &[String]) -> Result<(), String> {
    if args.len() > 1 || args.first().is_some_and(|a| a.starts_with('-')) {
        return Err("usage: sarissio show [model]     without a model: the one in use".into());
    }
    let status = helper("status", None)?;
    let settings = status.get("settings").cloned().unwrap_or(Json::Null);
    let in_use = text(&settings, "model");
    let wanted = args.first().map_or(in_use, String::as_str);
    // Hugging Face names the repository; without an answer, what is on disk is still shown.
    let published = ask("list");
    let published = published.as_ref().map_or(&[][..], |p| list(p, "models"));
    let is_it = |m: &&Json| {
        [text(m, "repo"), text(m, "file")]
            .iter()
            .any(|n| !n.is_empty() && key(n) == key(wanted))
    };
    let remote = published.iter().find(is_it);
    let file = remote.map_or(wanted, |m| text(m, "file"));
    let local = list(&status, "models")
        .iter()
        .find(|m| key(text(m, "file")) == key(file));
    // A model for NVIDIA cards is a folder, listed apart.
    let folders = ask("nvidia");
    let folders = folders.as_ref().map_or(&[][..], |f| list(f, "models"));
    if let (None, Some(model)) = (local.or(remote), find_folder(folders, wanted)) {
        show_folder(model);
        return Ok(());
    }
    let Some(model) = local.or(remote) else {
        return Err(format!("No model called {wanted}. `sarissio pull` lists them."));
    };

    let row = |name: &str, value: String| say(&format!("    {}  {value}", Paint::out().dim(&format!("{name:<12}"))));
    row("Model", text(model, "file").to_owned());
    if let Some(repo) = remote.map(|m| text(m, "repo")) {
        row("Page", format!("https://huggingface.co/{repo}"));
    }
    if !text(model, "base").is_empty() {
        row("Based on", text(model, "base").to_owned());
    }
    row("Size", gb(num(model, "bytes")));
    let input = if jv::truthy(model.get("vision")) {
        "text and images"
    } else {
        "text"
    };
    row("Input", input.to_owned());
    row(
        "Reasoning",
        if jv::truthy(model.get("reasoning")) {
            "yes"
        } else {
            "no"
        }
        .to_owned(),
    );
    row(
        "On server",
        if local.is_some() {
            "yes"
        } else {
            "no, `sarissio pull` downloads it"
        }
        .to_owned(),
    );
    if local.is_some() && text(model, "file") == in_use {
        row(
            "In use",
            format!(
                "yes: {:.0} token context, {:.0} agents at once",
                num(&settings, "context"),
                num(&settings, "seqs")
            ),
        );
    } else if local.is_some() {
        row("In use", "no".to_owned());
    }
    Ok(())
}

/// Waits for the download to end, saying how far it is.
fn follow() -> Result<(), String> {
    let terminal = std::io::stdout().is_terminal();
    let mut before: Option<(Instant, f64)> = None;
    loop {
        let now = ask("state")?;
        let (got, bytes) = (num(&now, "got"), num(&now, "bytes"));
        match text(&now, "state") {
            "running" => {
                let speed = before.map_or(0.0, |(at, then)| (got - then).max(0.0) / at.elapsed().as_secs_f64());
                before = Some((Instant::now(), got));
                let done = if bytes > 0.0 { 100.0 * got / bytes } else { 0.0 };
                // Everything has arrived: what is left is reading it all back for the checksum.
                let line = if bytes > 0.0 && got >= bytes {
                    "checking the file".to_owned()
                } else {
                    format!("{} of {}  {done:.0}%  {:.0} MB/s", gb(got), gb(bytes), speed / 1e6)
                };
                if terminal {
                    print!("\r{line:<60}");
                    let _ = std::io::stdout().flush();
                } else {
                    println!("{line}");
                }
                sleep(Duration::from_secs(if terminal { 1 } else { 10 }));
            }
            state => {
                if terminal && before.is_some() {
                    println!();
                }
                return match state {
                    "ok" => Ok(()),
                    "stopped" => Err("The download was stopped. Run it again to carry on.".into()),
                    _ => Err("The download failed. Run it again to carry on.".into()),
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{folder_key, key};

    #[test]
    fn an_nvidia_build_answers_to_the_short_name() {
        assert_eq!(
            folder_key("sarissio/Qwen4-35B-A3B-W4A16"),
            key("sarissio/Qwen4-35B-A3B-RAD")
        );
    }

    #[test]
    fn a_model_is_found_by_any_of_its_names() {
        let repo = key("sarissio/Muse-Glimmer-1.5-30B-RAD");
        for name in [
            "muse-glimmer-1.5-30b",
            "Muse-Glimmer-1.5-30B-RAD",
            "sarissio/muse-glimmer-1.5-30b-rad",
        ] {
            assert_eq!(key(name), repo, "{name}");
        }
        assert_eq!(key("muse-glimmer-1.5-30b-w4a8.rad"), key("muse-glimmer-1.5-30b-w4a8"));
    }
}
