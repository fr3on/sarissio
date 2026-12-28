//! The API key agents use.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use sarissio_common::history;
use sarissio_common::json::Json;
use sarissio_common::jv::{obj, s};
use sarissio_common::named::{self, Key};

use crate::paths::Paths;
use crate::settings::{environment, settings};
use crate::system::read;
use crate::Result;

pub fn key_file(paths: &Paths) -> PathBuf {
    paths.env.with_file_name("api-key")
}

/// The key file the gateway is told to read: the one named in its settings, which may be
/// the user's own, or ours.
pub fn key_in_use(paths: &Paths) -> PathBuf {
    let env = environment(paths).unwrap_or_default();
    let extra = env.iter().find(|f| f.0 == "GATEWAY_EXTRA").map_or("", |f| &f.1);
    let mut words = extra.split_whitespace().skip_while(|w| *w != "--key-file").skip(1);
    words.next().map_or_else(|| key_file(paths), PathBuf::from)
}

/// The API key, made the first time it is needed; only this user can read it.
pub fn make_key(paths: &Paths) -> Result<()> {
    if fs::read_to_string(key_file(paths)).is_ok_and(|k| !k.trim().is_empty()) {
        return Ok(());
    }
    let key = new_key()?;
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(key_file(paths))
        .and_then(|mut f| writeln!(f, "{key}"))
        .map_err(|e| format!("API key: {e}"))
}

fn new_key() -> Result<String> {
    let mut random = [0u8; 24];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut random))
        .map_err(|e| format!("no random numbers: {e}"))?;
    let hex: String = random.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("sr-{hex}"))
}

/// Write the list whole, in a file only this user can read, then put it in place.
fn keep(path: &Path, keys: &[Key]) -> Result<()> {
    let line = |k: &Key| {
        format!(
            "{}\t{}{}\n",
            k.name,
            k.key,
            if k.inference_only { "\tinference" } else { "" }
        )
    };
    let text: String = keys.iter().map(line).collect();
    let new = path.with_extension("new");
    let _ = fs::remove_file(&new);
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .and_then(|()| fs::rename(&new, path))
        .map_err(|e| format!("API keys: {e}"))
}

/// Add or remove a named key in the list at `path`. Only a new key is ever returned.
fn change(path: &Path, verb: &str, name: &str, inference_only: bool) -> Result<Json> {
    // One process per request: the list is read and written back by one at a time.
    let lock = fs::File::create(path.with_extension("lock")).map_err(|e| format!("lock: {e}"))?;
    lock.lock().map_err(|e| format!("lock: {e}"))?;
    let mut keys = named::read(path);
    let held = keys.iter().any(|k| k.name == name);
    let mut answer = Vec::new();
    match verb {
        "list" => {}
        "add" => {
            let fine = |c: char| c.is_ascii_alphanumeric() || " ._-".contains(c);
            if name.is_empty() || name.len() > 32 || name.trim() != name || !name.chars().all(fine) {
                return Err("A name is up to 32 letters, digits, spaces, dots, dashes or underscores.".into());
            }
            if held {
                return Err("There is already a key with that name.".into());
            }
            if keys.len() >= 32 {
                return Err("That is the most keys there can be; revoke one first.".into());
            }
            let key = new_key()?;
            keys.push(Key {
                name: name.to_owned(),
                key: key.clone(),
                inference_only,
            });
            keep(path, &keys)?;
            answer.push(("key", s(key)));
        }
        "remove" => {
            if !held {
                return Err("There is no key with that name.".into());
            }
            keys.retain(|k| k.name != name);
            keep(path, &keys)?;
        }
        _ => return Err("unknown action".into()),
    }
    answer.push(("names", Json::Array(keys.iter().map(|k| s(k.name.clone())).collect())));
    // Enough to tell keys apart, never the key itself.
    let entry = |k: &Key| {
        let tail = k.key.get(k.key.len().saturating_sub(4)..).unwrap_or("");
        let scope = if k.inference_only { "inference" } else { "full" };
        obj([("name", s(k.name.clone())), ("tail", s(tail)), ("scope", s(scope))])
    };
    answer.push(("entries", Json::Array(keys.iter().map(entry).collect())));
    Ok(Json::Object(
        answer.into_iter().map(|(n, v)| (n.to_owned(), v)).collect(),
    ))
}

/// The keys of persons and devices, beside the main one.
pub fn keys(paths: &Paths, args: &Json) -> Result<Json> {
    let text = |key: &str| args.get(key).and_then(Json::as_str).unwrap_or("");
    let verb = match text("do") {
        "" => "list",
        verb => verb,
    };
    if verb == "add" && !settings(paths)?.auth {
        return Err("Turn on \"Require API key\" and save first.".into());
    }
    let mut answer = change(
        &named::beside(&key_in_use(paths)),
        verb,
        text("name"),
        text("scope") == "inference",
    )?;
    if let Json::Object(answer) = &mut answer {
        answer.push(("used".to_owned(), last_used(paths)));
        answer.push(("required".to_owned(), Json::Bool(settings(paths)?.auth)));
    }
    Ok(answer)
}

/// When each named key was last seen, in seconds. Nothing recorded is an empty list.
fn last_used(paths: &Paths) -> Json {
    let rows = history::open(&paths.history).and_then(|db| {
        history::rows(
            &db,
            "SELECT json_object('name', who, 't', max(at)) FROM requests WHERE who IS NOT NULL GROUP BY who",
            &[],
        )
    });
    Json::Array(rows.unwrap_or_default())
}

/// Shown only when asked for, never with the status or the settings files.
pub fn key(paths: &Paths) -> Result<Json> {
    if !settings(paths)?.auth {
        return Err("The API key is off.".into());
    }
    Ok(obj([("key", s(read(&key_in_use(paths))?.trim()))]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_added_and_revoked() {
        let folder = std::env::temp_dir().join(format!("keys-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("api-keys");
        let made = change(&path, "add", "my mac", false).unwrap();
        let key = made.get("key").and_then(Json::as_str).unwrap().to_owned();
        assert_eq!(
            named::read(&path),
            [Key {
                name: "my mac".into(),
                key,
                inference_only: false
            }]
        );
        change(&path, "add", "ci", true).unwrap();
        assert!(named::read(&path)[1].inference_only);
        change(&path, "remove", "ci", false).unwrap();
        assert!(change(&path, "add", "my mac", false).is_err());
        for bad in ["", " x", "a\tb", "a\nb"] {
            assert!(change(&path, "add", bad, false).is_err(), "{bad:?}");
        }
        assert!(change(&path, "list", "", false).unwrap().get("key").is_none());
        change(&path, "remove", "my mac", false).unwrap();
        assert!(named::read(&path).is_empty());
        // Changes made at the same time do not undo each other.
        std::thread::scope(|at_once| {
            for n in 0..8 {
                let path = &path;
                at_once.spawn(move || change(path, "add", &format!("k{n}"), false).unwrap());
            }
        });
        assert_eq!(named::read(&path).len(), 8);
        fs::remove_dir_all(folder).unwrap();
    }
}
