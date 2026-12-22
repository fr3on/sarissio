//! What is installed on the server, under the user's home folder, and the service names.
//! The gateway's and the helper's names predate the repository; the deploy scripts put
//! them here, and an app on another computer looks for them here over SSH.

/// The control helper, run by the studio.
pub const HELPER: &str = "rust_proxy/bin/agent-studio";
/// The studio's program, as `sync-admin` is asked of it from another computer.
pub const STUDIO: &str = "history_search/target/release/sarissio";

pub const ENGINE_UNIT: &str = "agent-radiance";
pub const GATEWAY_UNIT: &str = "agent-proxy";
