//! Keys given to one person or device each, beside the main one: a `name<TAB>key` per line.

use std::fs;
use std::path::{Path, PathBuf};

/// Where they are kept, next to the main key.
pub fn beside(key_file: &Path) -> PathBuf {
    key_file.with_file_name("api-keys")
}

/// One key: whose it is, and whether it may only ask the model.
#[derive(Debug, PartialEq)]
pub struct Key {
    pub name: String,
    pub key: String,
    /// Not the gateway's status page or metrics: only the model.
    pub inference_only: bool,
}

/// Every key. A missing file means there are none. A line without a third column is a key
/// made before there were scopes, which may do all the gateway does.
pub fn read(path: &Path) -> Vec<Key> {
    let text = fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(name, rest)| {
            let (key, scope) = rest.split_once('\t').unwrap_or((rest, ""));
            Key {
                name: name.to_owned(),
                key: key.to_owned(),
                inference_only: scope == "inference",
            }
        })
        .filter(|k| !k.name.is_empty() && !k.key.is_empty())
        .collect()
}
