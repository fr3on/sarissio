//! Where everything this helper touches lives.

use std::env;
use std::path::PathBuf;

pub struct Paths {
    pub engine_dir: PathBuf,
    pub yaml: PathBuf,
    pub env: PathBuf,
    pub history: PathBuf,
    /// What the installer and the updater leave: version, source, state and log.
    pub data: PathBuf,
    pub engine: String, // address of the model server, on this machine only
}

impl Paths {
    pub fn new() -> Paths {
        let home = PathBuf::from(env::var("HOME").unwrap_or_default());
        // A link made by install.sh to the folder that holds Radiance and the models.
        let engine_dir = home.join(".local/share/sarissio/engine");
        Paths {
            yaml: home.join(".config/sarissio/sarissio-engine.yaml"),
            env: home.join(".config/sarissio/sarissio-gateway.env"),
            history: home.join(".local/share/sarissio/history"), // outside the synced source
            data: home.join(".local/share/sarissio"),
            engine_dir,
            engine: env::var("STUDIO_ENGINE").unwrap_or_else(|_| "127.0.0.1:25603".into()),
        }
    }
}
