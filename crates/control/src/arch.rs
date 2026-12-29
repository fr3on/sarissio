//! What a `.rad` file records about its model, read from its header (Radiance's `rad_format.h`):
//! a few short reads, never the weights.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj, s};

const HEADER: usize = 88;
const ROW: usize = 24;
/// A row of the file's tensor directory (`RadFileEntry`), and where its size is in it.
const ENTRY: usize = 136;
const BYTES: usize = 112;
const INT: u32 = 1;
const STR: u32 = 2;

fn at(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap_or_default())
}

fn read(file: &mut File, offset: u64, length: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = Vec::with_capacity(length);
    file.take(length as u64).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// A string of the file's string table, cut at 120 bytes: names and numbers are shorter.
fn text(file: &mut File, table: u64, offset: u64) -> Option<String> {
    let bytes = read(file, table.checked_add(offset)?, 120)?;
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
}

/// The bytes of a model's n-gram tables, which the engine can keep off the card. 0 if the file
/// has none or cannot be read.
pub fn lookup_bytes(path: &Path) -> u64 {
    tables(path).unwrap_or(0)
}

fn tables(path: &Path) -> Option<u64> {
    let mut file = File::open(path).ok()?;
    let header = read(&mut file, 0, 104)?;
    if header.len() < 104 || &header[..4] != b"RAD1" {
        return None;
    }
    let (strings, rows, count) = (at(&header, 56), at(&header, 88), at(&header, 96).min(200_000));
    let entries = read(&mut file, rows, count as usize * ENTRY)?;
    let mut total = 0u64;
    for entry in entries.chunks_exact(ENTRY) {
        let size = at(entry, BYTES);
        // Only a large tensor can matter, so the others' names are not read.
        if size >= 1 << 28 && text(&mut file, strings, at(entry, 0))?.ends_with("ple_ngram.weight") {
            total = total.saturating_add(size);
        }
    }
    Some(total)
}

/// `null` for a file that is not a readable model.
pub fn of(path: &Path) -> Json {
    parse(path).unwrap_or(Json::Null)
}

fn parse(path: &Path) -> Option<Json> {
    let mut file = File::open(path).ok()?;
    let header = read(&mut file, 0, HEADER)?;
    if header.len() < HEADER || &header[..4] != b"RAD1" {
        return None;
    }
    let (table, rows, count) = (at(&header, 56), at(&header, 72), at(&header, 80).min(2000));
    let family = text(&mut file, table, at(&header, 16))?;
    let meta = read(&mut file, rows, count as usize * ROW)?;

    let (mut layers, mut width, mut heads, mut experts, mut used, mut context) = (0, 0, 0, 0, 0, 0);
    let (mut every, mut streams, mut drafts, mut lookup) = (0, 0, 0, 0);
    let mut drafter = 0;
    for row in meta.chunks_exact(ROW) {
        let kind = u32::from_le_bytes(row[8..12].try_into().unwrap_or_default());
        if kind != INT && kind != STR {
            continue;
        }
        let key = text(&mut file, table, at(row, 0))?;
        // A drafter packed beside the model, such as DFlash, is described under `draft.`.
        let name = if key == "draft.num_hidden_layers" {
            "drafter"
        } else {
            key.rsplit('.').next().unwrap_or_default()
        };
        let slot = match name {
            "drafter" => &mut drafter,
            "n_layers" => &mut layers,
            "n_embd" => &mut width,
            "n_head" => &mut heads,
            "n_expert" => &mut experts,
            "n_expert_used" => &mut used,
            "n_ctx_train" => &mut context,
            "full_attention_interval" => &mut every,
            "hc_count" => &mut streams,
            "mtp_num_hidden_layers" => &mut drafts,
            "ple_layer_ids" => &mut lookup,
            _ => continue,
        };
        *slot = if kind == INT {
            at(row, 16)
        } else {
            text(&mut file, table, at(row, 16))?.parse().unwrap_or(0)
        };
    }
    Some(obj([
        ("family", s(family)),
        ("layers", n(layers)),
        ("width", n(width)),
        ("heads", n(heads)),
        ("experts", n(experts)),
        ("used", n(used)),
        ("context", n(context)),
        ("attention_every", n(every)),
        ("streams", n(streams)),
        ("draft_layers", n(drafts)),
        ("drafter_layers", n(drafter)),
        ("lookup_layer", n(lookup)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_n_gram_table() {
        let strings = b"\0blk.1.ple_ngram.weight\0token_embd.weight\0";
        let mut file = vec![0u8; 104];
        file[..4].copy_from_slice(b"RAD1");
        let rows = 104 + strings.len() as u64;
        for (offset, value) in [(56, 104u64), (88, rows), (96, 2)] {
            file[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
        file.extend_from_slice(strings);
        for (name, size) in [(1u64, 3u64 << 30), (24, 1 << 30)] {
            let mut entry = [0u8; ENTRY];
            entry[..8].copy_from_slice(&name.to_le_bytes());
            entry[BYTES..BYTES + 8].copy_from_slice(&size.to_le_bytes());
            file.extend_from_slice(&entry);
        }
        let path = std::env::temp_dir().join(format!("arch-table-{}.rad", std::process::id()));
        std::fs::write(&path, file).unwrap();
        assert_eq!(lookup_bytes(&path), 3 << 30);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn reads_the_facts_from_a_header() {
        let mut strings = vec![0u8];
        let mut add = |text: &str| {
            let offset = strings.len() as u64;
            strings.extend_from_slice(text.as_bytes());
            strings.push(0);
            offset
        };
        let (family, layers, every, four) = (
            add("qwen4exp"),
            add("n_layers"),
            add("qwen4exp.full_attention_interval"),
            add("4"),
        );
        let mut rows = Vec::new();
        for (key, kind, value) in [(layers, INT, 40u64), (every, STR, four)] {
            rows.extend_from_slice(&key.to_le_bytes());
            rows.extend_from_slice(&kind.to_le_bytes());
            rows.extend_from_slice(&[0; 4]);
            rows.extend_from_slice(&value.to_le_bytes());
        }
        let mut file = vec![0u8; HEADER];
        file[..4].copy_from_slice(b"RAD1");
        let table = HEADER as u64;
        let meta = table + strings.len() as u64;
        for (offset, value) in [(16, family), (56, table), (72, meta), (80, 2)] {
            file[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
        file.extend(strings);
        file.extend(rows);
        let path = std::env::temp_dir().join(format!("sarissio-arch-{}.rad", std::process::id()));
        std::fs::write(&path, file).unwrap();
        let found = of(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(found.get("family").and_then(Json::as_str), Some("qwen4exp"));
        assert_eq!(found.get("layers"), Some(&n(40)));
        assert_eq!(found.get("attention_every"), Some(&n(4)));
        assert_eq!(of(Path::new("/nowhere.rad")), Json::Null);
    }
}
