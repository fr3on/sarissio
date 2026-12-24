//! What the graphics card reports, from the kernel's files.
use std::fs;
use std::path::{Path, PathBuf};

use crate::json::Json;

fn number(path: &Path, scale: f64) -> Json {
    let read = fs::read_to_string(path).ok().and_then(|t| t.trim().parse::<i64>().ok());
    read.map_or(Json::Null, |v| Json::Number((v as f64 / scale).to_string()))
}

/// The card with the most memory: its memory in bytes and its folder under /sys.
pub fn card() -> Option<(u64, PathBuf)> {
    let cards = fs::read_dir("/sys/class/drm").into_iter().flatten().flatten();
    let best = cards
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_prefix("card")
                .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()))
        })
        .filter_map(|e| {
            let device = e.path().join("device");
            let total = fs::read_to_string(device.join("mem_info_vram_total")).ok()?;
            Some((total.trim().parse::<u64>().ok()?, device))
        })
        .max();
    best.filter(|c| c.0 > 0)
}

/// How many cards there are to split a model over: those with 8 GB or more, so a processor's
/// own graphics is not counted.
pub fn count() -> usize {
    let Ok(cards) = fs::read_dir("/sys/class/drm") else {
        return 0;
    };
    cards
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_prefix("card")
                .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()))
        })
        .filter_map(|e| fs::read_to_string(e.path().join("device/mem_info_vram_total")).ok())
        .filter(|total| total.trim().parse::<u64>().is_ok_and(|t| t >= 8 << 30))
        .count()
}

/// What the card is doing now, or null.
pub fn read() -> Json {
    let Some((total, device)) = card() else {
        return Json::Null;
    };
    let hwmon = fs::read_dir(device.join("hwmon"))
        .into_iter()
        .flatten()
        .flatten()
        .next()
        .map(|e| e.path())
        .unwrap_or_default();
    let fields = [
        ("used", number(&device.join("mem_info_vram_used"), 1.0)),
        ("total", Json::Number(total.to_string())),
        ("busy", number(&device.join("gpu_busy_percent"), 1.0)),
        ("temp", number(&hwmon.join("temp1_input"), 1000.0)),
        ("watts", number(&hwmon.join("power1_average"), 1e6)),
    ];
    Json::Object(fields.map(|(k, v)| (k.to_owned(), v)).into())
}
