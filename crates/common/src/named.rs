//! Keys given to one person or device each, beside the main one: a `name<TAB>key` per line.

use std::fs;
use std::path::{Path, PathBuf};

/// Where they are kept, next to the main key.
pub fn beside(key_file: &Path) -> PathBuf {
    key_file.with_file_name("api-keys")
}

/// Every name and its key. A missing file means there are none.
pub fn read(path: &Path) -> Vec<(String, String)> {
    let text = fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(name, key)| !name.is_empty() && !key.is_empty())
        .map(|(name, key)| (name.to_owned(), key.to_owned()))
        .collect()
}
