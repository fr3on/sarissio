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
    // Put there by install.sh, when a build for a Mac came with the source.
    let home = std::env::var("HOME").unwrap_or_default();
    let mac = std::path::Path::new(&home).join(".local/share/sarissio/downloads/sarissio-macos-arm64");
    let mut found = vec![("sarissio-macos-arm64", mac)];
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        found.push(("sarissio-linux-x86_64", program));
    }
    found.retain(|f| f.1.is_file());
    found
}
