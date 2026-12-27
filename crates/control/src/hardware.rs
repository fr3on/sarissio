//! `hardware`: what the server is made of. It rarely changes, so it is asked for once.

use std::fs;
use std::path::Path;

use sarissio_common::gpu;
use sarissio_common::json::Json;
use sarissio_common::jv::{obj, s};

use crate::system::run;
use crate::Result;

fn line(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).map_or_else(|_| String::new(), |t| t.trim().to_owned())
}

/// The value of the first line that starts with `key`, after its `separator`.
fn field(text: &str, key: &str, separator: char) -> String {
    let found = text
        .lines()
        .find(|l| l.starts_with(key))
        .and_then(|l| l.split_once(separator));
    found.map_or_else(String::new, |f| f.1.trim().trim_matches('"').to_owned())
}

/// lspci ends a card's line with its names: "... Navi 48 [Radeon AI PRO R9700] (rev c0)".
fn card_name(listed: &str) -> String {
    let name = listed.rsplit_once('[').and_then(|r| r.1.split_once(']'));
    name.map_or_else(String::new, |n| n.0.to_owned())
}

/// "HIP version: 7.2.53211-9999" is ROCm 7.2.
fn rocm(said: &str) -> String {
    let version = field(said, "HIP version", ':');
    version.split('.').take(2).collect::<Vec<_>>().join(".")
}

/// The firmware writes "11/26/2026"; anything else is kept as it is.
fn date(written: &str) -> String {
    match written.split('/').collect::<Vec<_>>()[..] {
        [month, day, year] => format!("{year}-{month}-{day}"),
        _ => written.to_owned(),
    }
}

/// The fastest the card can talk to the processor: the slowest link on the way to it,
/// which may be the board's slot and not the card.
fn link(device: &Path) -> String {
    let real = fs::canonicalize(device).unwrap_or_default();
    let number = |path: &Path| {
        line(path)
            .split(' ')
            .next()
            .and_then(|n| n.parse::<f64>().ok())
            .filter(|n| *n > 0.0)
    };
    let hops = real.ancestors().filter_map(|hop| {
        Some((
            number(&hop.join("max_link_speed"))?,
            number(&hop.join("max_link_width"))?,
        ))
    });
    let slowest = hops.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)));
    slowest.map_or_else(String::new, |(speed, width)| format!("PCIe {speed} GT/s x{width}"))
}

pub fn hardware() -> Result<Json> {
    let dmi = |name: &str| line(format!("/sys/class/dmi/id/{name}"));
    let card = gpu::card();
    let (name, link) = card.as_ref().map_or_else(Default::default, |(_, device)| {
        let real = fs::canonicalize(device).unwrap_or_default();
        let slot = real
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        (
            card_name(&run("lspci", &["-s", &slot]).unwrap_or_default()),
            link(device),
        )
    });
    // NVIDIA's own tool names its cards; there are no files to look them up by.
    let name = match gpu::nvidia().into_iter().next() {
        Some(first) if card.is_none() => first.name,
        _ => name,
    };
    let hipcc = run("hipcc", &["--version"]).or_else(|_| run("/opt/rocm/bin/hipcc", &["--version"]));
    let cpu = field(&line("/proc/cpuinfo"), "model name", ':');
    let memory = field(&line("/proc/meminfo"), "MemTotal", ':');
    let memory = memory.split(' ').next().and_then(|kb| kb.parse::<u64>().ok());
    let system = field(&line("/etc/os-release"), "PRETTY_NAME=", '=');
    let kernel = line("/proc/sys/kernel/osrelease");
    let bios = [dmi("bios_version"), date(&dmi("bios_date"))];
    Ok(obj([
        // Lenovo keeps the readable model name in product_version, others in product_name.
        (
            "machine",
            s(Some(dmi("product_version"))
                .filter(|v| v.contains(' '))
                .unwrap_or_else(|| dmi("product_name"))),
        ),
        ("card", s(name)),
        ("link", s(link)),
        ("processor", s(cpu.trim_start_matches("AMD ").to_owned())),
        (
            "memory",
            s(memory.map_or_else(String::new, |kb| format!("{} GiB", (kb + (1 << 19)) >> 20))),
        ),
        ("system", s(system.split(" (").next().unwrap_or("").to_owned())),
        ("kernel", s(kernel.split('-').next().unwrap_or("").to_owned())),
        ("rocm", s(rocm(&hipcc.unwrap_or_default()))),
        (
            "bios",
            s(bios
                .into_iter()
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join(", ")),
        ),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_card_and_rocm() {
        let listed = "63:00.0 VGA compatible controller: Advanced Micro Devices, Inc. [AMD/ATI] Navi 48 [Radeon AI PRO R9700] (rev c0)";
        assert_eq!(card_name(listed), "Radeon AI PRO R9700");
        assert_eq!(rocm("HIP version: 7.2.53211-9999\nclang version 22"), "7.2");
        assert_eq!((card_name(""), rocm("")), (String::new(), String::new()));
        assert_eq!(date("11/26/2026"), "2026-11-26");
    }
}
