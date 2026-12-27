//! Whether a model suits this server's NVIDIA card, from what the model says about itself.
use std::process::Command;
use std::sync::OnceLock;

use sarissio_common::json::Json;
use sarissio_common::jv::{obj, s};

/// The largest card: its compute capability ("8.6" is (8, 6)) and its memory in bytes.
pub fn card() -> Option<((u32, u32), u64)> {
    static CARD: OnceLock<Option<((u32, u32), u64)>> = OnceLock::new();
    *CARD.get_or_init(|| {
        let out = Command::new("nvidia-smi")
            .args(["--query-gpu=compute_cap,memory.total", "--format=csv,noheader,nounits"])
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| largest(&String::from_utf8_lossy(&out.stdout)))?
    })
}

fn largest(listed: &str) -> Option<((u32, u32), u64)> {
    let one = |line: &str| {
        let (cap, mib) = line.split_once(',')?;
        let (major, minor) = cap.trim().split_once('.')?;
        let memory = mib.trim().parse::<u64>().ok()? * 1024 * 1024;
        Some(((major.parse().ok()?, minor.parse().ok()?), memory))
    };
    listed.lines().filter_map(one).max_by_key(|c| c.1)
}

/// The number format of the weights, from a model's config.json. Empty when they are not packed.
fn format(config: &Json) -> &'static str {
    let Some(q) = config
        .get("quantization_config")
        .or_else(|| config.get("text_config")?.get("quantization_config"))
    else {
        return "";
    };
    let mut said = String::new();
    q.write(&mut said);
    let said = said.to_ascii_lowercase();
    // NVFP4 first: its config can name other formats for the layers it leaves alone.
    [
        ("nvfp4", "NVFP4"),
        ("fp4", "NVFP4"),
        ("awq", "AWQ"),
        ("gptq", "GPTQ"),
        ("fp8", "FP8"),
    ]
    .iter()
    .find(|(mark, _)| said.contains(mark))
    .map_or("other", |f| f.1)
}

/// "good", "limited" or "no", and why.
fn judge(format: &str, cap: (u32, u32), memory: u64, weights: u64) -> (&'static str, &'static str) {
    // Seen on an A6000: SGLang has no FP8 kernel for these models before Ada.
    if format == "FP8" && cap < (8, 9) {
        return ("no", "This card's generation cannot run FP8 for this kind of model.");
    }
    // SGLang takes at most this much of a card by default; chat memory comes out of the same share.
    if weights as f64 > memory as f64 * 0.85 {
        return ("no", "The weights are too big for this card.");
    }
    if format == "NVFP4" && cap.0 < 10 {
        return (
            "limited",
            "NVFP4 is made for Blackwell cards. It has not been tried on this one.",
        );
    }
    if weights as f64 > memory as f64 * 0.65 {
        return ("limited", "The weights leave little of the card for chat memory.");
    }
    ("good", "This card runs this format, with room left for chat memory.")
}

/// What to show beside a model, or null where there is no NVIDIA card to judge by.
pub fn of(config: Option<&Json>, weights: u64) -> Json {
    let (Some((cap, memory)), Some(config)) = (card(), config) else {
        return Json::Null;
    };
    let format = format(config);
    let (level, why) = judge(format, cap, memory, weights);
    obj([("level", s(level)), ("format", s(format)), ("why", s(why))])
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    #[test]
    fn a_model_is_judged_by_the_card_and_its_format() {
        let (cap, memory) = largest("8.6, 46068\n").unwrap();
        let of = |f, weights| judge(f, cap, memory, weights).0;
        assert_eq!(of("FP8", 34 * GIB), "no");
        assert_eq!(of("AWQ", 24 * GIB), "good");
        assert_eq!(of("", 70 * GIB), "no");
        assert_eq!(of("NVFP4", 20 * GIB), "limited");
        assert_eq!(judge("FP8", (9, 0), 80 * GIB, 34 * GIB).0, "good");
    }

    #[test]
    fn the_format_is_read_from_the_config() {
        let of = |text: &str| format(&Json::parse(text).unwrap());
        assert_eq!(of(r#"{"quantization_config":{"quant_method":"awq"}}"#), "AWQ");
        assert_eq!(
            of(r#"{"text_config":{"quantization_config":{"quant_method":"fp8"}}}"#),
            "FP8"
        );
        assert_eq!(of(r#"{}"#), "");
    }
}
