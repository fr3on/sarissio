//! The API key agents use.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use sarissio_common::json::Json;
use sarissio_common::jv::{obj, s};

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
    let mut random = [0u8; 24];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut random))
        .map_err(|e| format!("no random numbers: {e}"))?;
    let key: String = random.iter().map(|b| format!("{b:02x}")).collect();
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(key_file(paths))
        .and_then(|mut f| writeln!(f, "sr-{key}"))
        .map_err(|e| format!("API key: {e}"))
}

/// Shown only when asked for, never with the status or the settings files.
pub fn key(paths: &Paths) -> Result<Json> {
    if !settings(paths)?.auth {
        return Err("The API key is off.".into());
    }
    Ok(obj([("key", s(read(&key_in_use(paths))?.trim()))]))
}
