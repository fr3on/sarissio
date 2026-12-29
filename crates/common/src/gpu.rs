//! What the graphics card reports, from the kernel's files.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::json::Json;

fn number(path: &Path, scale: f64) -> Json {
    let read = fs::read_to_string(path).ok().and_then(|t| t.trim().parse::<i64>().ok());
    read.map_or(Json::Null, |v| Json::Number((v as f64 / scale).to_string()))
}

/// The card with the most memory: its memory in bytes and its folder under /sys.
pub fn card() -> Option<(u64, PathBuf)> {
    // A server with both makes: SGLang runs on the NVIDIA cards, so those are the ones shown.
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    if home.join(".config/sarissio/sglang.json").exists() && !nvidia().is_empty() {
        return None;
    }
    amd()
}

/// The AMD card with the most memory, whatever the engine.
pub fn amd() -> Option<(u64, PathBuf)> {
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
    if card().is_none() {
        return nvidia().iter().filter(|c| c.total >= 8192.0).count();
    }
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

/// The graphics driver in use and its version. NVIDIA's module has its own; AMD's carries one
/// only when installed apart from the kernel, and otherwise is the kernel's.
pub fn driver() -> Json {
    let read = |path: &str| fs::read_to_string(path).ok().map(|v| v.trim().to_owned());
    let said = if card().is_none() {
        read("/sys/module/nvidia/version").map(|v| format!("NVIDIA {v}"))
    } else if let Some(version) = read("/sys/module/amdgpu/version") {
        Some(format!("amdgpu {version}"))
    } else {
        read("/proc/sys/kernel/osrelease").map(|k| format!("amdgpu · Linux {}", release(&k)))
    };
    said.map_or(Json::Null, Json::String)
}

/// A kernel's version without the distribution's additions.
fn release(kernel: &str) -> &str {
    kernel.split('-').next().unwrap_or(kernel)
}

/// One NVIDIA card as its own tool reports it; memory in MiB. NVIDIA's driver has none of the
/// files AMD's has.
pub struct Nvidia {
    pub name: String,
    used: Option<f64>,
    pub total: f64,
    busy: Option<f64>,
    temp: Option<f64>,
    watts: Option<f64>,
}

fn parse(listed: &str) -> Vec<Nvidia> {
    let one = |line: &str| {
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        // A reading the card does not give is written as "[N/A]".
        let number = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok());
        Some(Nvidia {
            name: f.first()?.to_string(),
            used: number(1),
            total: number(2)?,
            busy: number(3),
            temp: number(4),
            watts: number(5),
        })
    };
    listed.lines().filter_map(one).collect()
}

/// The NVIDIA cards, or none where there is no `nvidia-smi`.
pub fn nvidia() -> Vec<Nvidia> {
    let fields = "--query-gpu=name,memory.used,memory.total,utilization.gpu,temperature.gpu,power.draw";
    let said = Command::new("nvidia-smi")
        .args([fields, "--format=csv,noheader,nounits"])
        .output();
    match said {
        Ok(out) if out.status.success() => parse(&String::from_utf8_lossy(&out.stdout)),
        _ => Vec::new(),
    }
}

/// The NVIDIA card with the most memory, in the same shape as an AMD one.
fn read_nvidia() -> Json {
    let Some(card) = nvidia().into_iter().max_by(|a, b| a.total.total_cmp(&b.total)) else {
        return Json::Null;
    };
    let value = |v: Option<f64>| v.map_or(Json::Null, |v| Json::Number(v.to_string()));
    let bytes = |mib: f64| mib * 1024.0 * 1024.0;
    let fields = [
        ("used", value(card.used.map(bytes))),
        ("total", value(Some(bytes(card.total)))),
        ("busy", value(card.busy)),
        ("temp", value(card.temp)),
        ("watts", value(card.watts)),
    ];
    Json::Object(fields.map(|(k, v)| (k.to_owned(), v)).into())
}

/// Every card of 8 GB or more, both makes, for a server with more than one.
pub fn all() -> Json {
    let value = |v: Option<f64>| v.map_or(Json::Null, |v| Json::Number(v.to_string()));
    let text = |t: &str| Json::String(t.to_owned());
    let object = |fields: Vec<(&str, Json)>| Json::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    let mut found: Vec<PathBuf> = fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_prefix("card")
                .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|e| e.path().join("device"))
        .collect();
    found.sort();
    let mut cards = Vec::new();
    for device in found {
        let total = fs::read_to_string(device.join("mem_info_vram_total")).ok();
        let Some(total) = total
            .and_then(|t| t.trim().parse::<u64>().ok())
            .filter(|t| *t >= 8 << 30)
        else {
            continue;
        };
        let mut fields = vec![("vendor", text("amd")), ("name", Json::Null)];
        if let Ok(name) = fs::read_to_string(device.join("product_name")) {
            fields[1] = ("name", text(name.trim()));
        }
        let Json::Object(read) = readings(total, &device) else {
            continue;
        };
        let mut card = object(fields);
        if let Json::Object(card) = &mut card {
            card.extend(read);
        }
        cards.push(card);
    }
    for card in nvidia().into_iter().filter(|c| c.total >= 8192.0) {
        let bytes = |mib: f64| mib * 1024.0 * 1024.0;
        cards.push(object(vec![
            ("vendor", text("nvidia")),
            ("name", text(&card.name)),
            ("used", value(card.used.map(bytes))),
            ("total", value(Some(bytes(card.total)))),
            ("busy", value(card.busy)),
            ("temp", value(card.temp)),
            ("watts", value(card.watts)),
        ]));
    }
    Json::Array(cards)
}

/// What an AMD card's own files say.
fn readings(total: u64, device: &Path) -> Json {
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
        // Revolutions a minute; NVIDIA's tool gives a percentage only, so its cards have none.
        ("fan", number(&hwmon.join("fan1_input"), 1.0)),
    ];
    Json::Object(fields.map(|(k, v)| (k.to_owned(), v)).into())
}

/// What the card is doing now, or null.
pub fn read() -> Json {
    let Some((total, device)) = card() else {
        return read_nvidia();
    };
    readings(total, &device)
}

/// An NVIDIA card and no AMD one.
pub fn nvidia_only() -> bool {
    !nvidia().is_empty() && amd().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_nvidia_smi_lists() {
        let cards = parse("NVIDIA H100 80GB HBM3, 65436, 81559, 0, 33, 125.85\nTesla T4, [N/A], 15360, 5, 40, [N/A]\n");
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].name, "NVIDIA H100 80GB HBM3");
        assert_eq!((cards[0].total, cards[0].watts), (81559.0, Some(125.85)));
        assert_eq!((cards[1].used, cards[1].watts), (None, None));
    }
}
