//! `token`: the user's own Hugging Face token, used for model downloads.
//!
//! It is kept in a file only this user can read, as the header curl sends (`-H @file`),
//! so it is never in a command line, a log or an answer. It is sent to huggingface.co only;
//! curl does not repeat it to the host a download is redirected to.

use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use sarissio_common::json::Json;
use sarissio_common::jv::{obj, s, text};

use crate::paths::Paths;
use crate::Result;

const WHO: &str = "https://huggingface.co/api/whoami-v2";

fn header_file(paths: &Paths) -> PathBuf {
    paths.env.with_file_name("hf-header")
}

/// What to add to curl's arguments for a request to huggingface.co: nothing without a token.
pub fn curl_args(paths: &Paths) -> Vec<String> {
    let file = header_file(paths);
    if !file.is_file() {
        return Vec::new();
    }
    vec!["-H".to_owned(), format!("@{}", file.display())]
}

fn well_formed(token: &str) -> bool {
    let rest = token.strip_prefix("hf_").unwrap_or("");
    (10..=200).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// A new file only this user can read.
fn write_private(path: &Path, content: &str) -> std::io::Result<()> {
    let _ = fs::remove_file(path);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(content.as_bytes())
}

/// Ask Hugging Face whose token it is, then keep it. A wrong one is not kept: the hub
/// refuses it even for public models, so every download would fail.
fn set(paths: &Paths, token: &str) -> Result<Json> {
    if !well_formed(token) {
        return Err("That does not look like a Hugging Face token (it starts with hf_).".into());
    }
    let kept = header_file(paths);
    let new = kept.with_extension("new");
    write_private(&new, &format!("Authorization: Bearer {token}\n")).map_err(|e| format!("Token: {e}"))?;
    let done = Command::new("curl")
        .args(["-sfL", "--max-time", "15", "-H"])
        .arg(format!("@{}", new.display()))
        .arg(WHO)
        .output();
    let name = done
        .ok()
        .filter(|d| d.status.success())
        .and_then(|d| Json::parse(&String::from_utf8_lossy(&d.stdout)))
        .map(|who| text(&who, "name").to_owned());
    let Some(name) = name else {
        let _ = fs::remove_file(&new);
        return Err("Hugging Face did not accept the token, or could not be reached.".into());
    };
    fs::rename(&new, &kept).map_err(|e| format!("Token: {e}"))?;
    Ok(obj([("set", Json::Bool(true)), ("name", s(name))]))
}

/// The answer never holds the token.
pub fn token(paths: &Paths, args: &Json) -> Result<Json> {
    match args.get("do").and_then(Json::as_str).unwrap_or("state") {
        "set" => set(paths, text(args, "token").trim()),
        "clear" => match fs::remove_file(header_file(paths)) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(format!("Token: {e}")),
            _ => Ok(obj([("set", Json::Bool(false))])),
        },
        "state" => Ok(obj([("set", Json::Bool(header_file(paths).is_file()))])),
        _ => Err("unknown action".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::well_formed;

    #[test]
    fn only_token_shaped_text_is_kept() {
        assert!(well_formed("hf_abcDEF0123456789"));
        for bad in [
            "",
            "hf_",
            "hf_short",
            "abcDEF0123456789",
            "hf_abcDEF0123456789\nX: y",
            "hf_abc def 0123456789",
        ] {
            assert!(!well_formed(bad), "{bad}");
        }
    }
}
