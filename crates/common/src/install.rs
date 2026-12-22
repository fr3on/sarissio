//! What is installed on the server, under the user's home folder, and the service names.
//! `install.sh` puts them here, and an app on another computer looks for them here over SSH.

/// The control helper, run by the studio.
pub const HELPER: &str = ".local/bin/sarissio-control";
/// The studio's program, as `sync-admin` is asked of it from another computer.
pub const STUDIO: &str = ".local/bin/sarissio";

pub const ENGINE_UNIT: &str = "sarissio-engine";
pub const GATEWAY_UNIT: &str = "sarissio-gateway";
