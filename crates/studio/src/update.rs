//! `sarissio update`: what the web app's Updates page does, from the terminal.

use std::io::Write;
use std::process::{Command, Stdio};

use sarissio_common::json::Json;
use sarissio_common::jv;

use crate::ui::{say, Paint};

const USAGE: &str = "usage: sarissio update              is there something newer?
       sarissio update --install    install it
  --replace   install a release over a copy that was not installed from one";

/// The helper installed beside this program does the work.
pub(crate) fn control(action: &str, input: &str) -> Result<Json, String> {
    let beside = std::env::current_exe()
        .ok()
        .map(|me| me.with_file_name("sarissio-control"));
    let program = beside
        .filter(|p| p.is_file())
        .unwrap_or_else(|| "sarissio-control".into());
    let failed = |e: std::io::Error| format!("sarissio-control: {e}. Run this on the server.");
    let mut child = Command::new(program)
        .arg(action)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input.as_bytes()).map_err(failed)?;
    }
    let done = child.wait_with_output().map_err(failed)?;
    let answer = Json::parse(&String::from_utf8_lossy(&done.stdout)).ok_or("the answer was not understood")?;
    match answer.get("error").and_then(Json::as_str) {
        Some(error) => Err(error.to_owned()),
        None => Ok(answer),
    }
}

/// A release over a copy that is not one may well be older than it.
fn would_replace(channel: &str, version: &str) -> bool {
    channel == "release" && !version.starts_with('v')
}

/// A line of release notes without its headings, author and address.
fn tidy(line: &str) -> Option<String> {
    let line = line.replace(char::is_control, " ");
    let line = line.trim().trim_start_matches(['*', '-']).trim();
    if line.is_empty() || line.starts_with('#') || line.starts_with("**Full Changelog") {
        return None;
    }
    Some(match line.split_once(" by @") {
        Some((title, rest)) => match rest.rsplit_once("/pull/") {
            Some((_, number)) => format!("{title} (#{number})"),
            None => title.to_owned(),
        },
        None => line.to_owned(),
    })
}

pub fn run(args: &[String]) -> Result<(), String> {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    if args.iter().any(|a| a != "--install" && a != "--replace") {
        return Err(USAGE.into());
    }
    let state = control("update", r#"{"do":"state"}"#)?;
    let (version, channel) = (jv::text(&state, "version"), jv::text(&state, "channel"));
    let paint = Paint::out();
    say(&format!(
        "\n  installed  {version}  {}",
        paint.dim(&format!("updates from: {channel}"))
    ));
    if matches!(state.get("running"), Some(Json::Bool(true))) {
        say(&format!(
            "  {} an update is running; its latest lines:",
            paint.warn("●")
        ));
        for line in jv::list(&state, "log").iter().rev().take(5).rev() {
            say(&format!("    {}", paint.dim(line.as_str().unwrap_or_default())));
        }
        return Ok(());
    }
    if jv::text(&state, "last") == "failed" {
        say(&format!(
            "  {} the last update failed: ~/.local/share/sarissio/update.log",
            paint.bad("✗")
        ));
    }
    // The answer can take a while, and silence looks like a hang.
    eprintln!("  {}", Paint::err().dim("checking…"));
    let found = control("update", r#"{"do":"check"}"#)?;
    let behind = matches!(found.get("behind"), Some(Json::Number(n)) if n != "0");
    if !behind {
        say(&format!("  {} up to date\n", paint.good("✓")));
        return Ok(());
    }
    let latest = jv::text(&found, "latest");
    let new = if latest.is_empty() { "commits upstream" } else { latest };
    say(&format!("  new        {}\n", paint.bold(new)));
    let changes: Vec<String> = jv::list(&found, "changes")
        .iter()
        .filter_map(|line| tidy(line.as_str()?))
        .collect();
    for line in changes.iter().take(10) {
        say(&format!("    · {line}"));
    }
    if changes.len() > 10 {
        say(&format!(
            "    {}",
            paint.dim(&format!("and {} more", changes.len() - 10))
        ));
    }
    if let Some(why) = found.get("blocked").and_then(Json::as_str) {
        return Err(format!("Cannot install: {why}"));
    }
    let replaces = would_replace(channel, version);
    if replaces {
        say(&format!("\n  {} this copy was not installed from a release.\n    Installing one replaces it, and may remove newer work.", paint.warn("!")));
    }
    if !has("--install") || (replaces && !has("--replace")) {
        let flags = if replaces { "--install --replace" } else { "--install" };
        say(&format!(
            "\n  to install: {}\n",
            paint.bold(&format!("sarissio update {flags}"))
        ));
        return Ok(());
    }
    control("update", r#"{"do":"run"}"#)?;
    say(&format!(
        "  {} started; `sarissio update` follows it\n",
        paint.good("✓")
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_notes_lose_their_clutter() {
        let line = "* Show one row per request by @fr3on in https://github.com/fr3on/sarissio/pull/14";
        assert_eq!(tidy(line).as_deref(), Some("Show one row per request (#14)"));
        assert_eq!(tidy("## What's Changed"), None);
    }

    #[test]
    fn a_hand_built_copy_is_not_replaced_without_asking() {
        assert!(would_replace("release", "unknown"));
        assert!(!would_replace("release", "v0.2.0"));
        assert!(!would_replace("git", "1a2b3c4d"));
    }
}
