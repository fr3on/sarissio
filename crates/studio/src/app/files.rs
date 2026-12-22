//! What the server hands out: the page, its assets and the sync program.

mod web {
    include!(concat!(env!("OUT_DIR"), "/web.rs"));
}

pub(crate) use web::{ASSETS, INDEX};

/// The sync program for another computer: its name and where it is.
pub(crate) fn downloads() -> Vec<(&'static str, std::path::PathBuf)> {
    let Ok(program) = std::env::current_exe() else {
        return Vec::new();
    };
    // history_search/target/release/sarissio
    let mac = program
        .ancestors()
        .nth(3)
        .map(|root| root.join("dist/sarissio-macos-arm64"));
    let mut found: Vec<_> = mac.map(|path| ("sarissio-macos-arm64", path)).into_iter().collect();
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        found.push(("sarissio-linux-x86_64", program));
    }
    found.retain(|f| f.1.is_file());
    found
}
