//! What the server hands out: the page, its assets and the sync program.

mod web {
    include!(concat!(env!("OUT_DIR"), "/web.rs"));
}

pub(crate) use web::{ASSETS, INDEX};

/// Sync for another computer, the Mac app and the Linux program: the name and where it is.
pub(crate) fn downloads() -> Vec<(&'static str, std::path::PathBuf)> {
    let Ok(program) = std::env::current_exe() else {
        return Vec::new();
    };
    // Put there by install.sh, when the Mac app's disk image came with the source.
    let home = std::env::var("HOME").unwrap_or_default();
    let mac = std::path::Path::new(&home).join(".local/share/sarissio/downloads/SarissioSync.dmg");
    let mut found = vec![("SarissioSync.dmg", mac)];
    // This program itself, so it runs on the server's kind of processor only.
    if cfg!(target_os = "linux") {
        let name = if cfg!(target_arch = "x86_64") {
            Some("sarissio-linux-x86_64")
        } else if cfg!(target_arch = "aarch64") {
            Some("sarissio-linux-aarch64")
        } else {
            None
        };
        found.extend(name.map(|n| (n, program)));
    }
    found.retain(|f| f.1.is_file());
    found
}
