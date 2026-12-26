//! What a `.rad` file records about its model, read from its header (Radiance's `rad_format.h`):
//! a few short reads, never the weights.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj, s};

const HEADER: usize = 88;
const ROW: usize = 24;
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
