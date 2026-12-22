//! Where everything this helper touches lives.

use std::env;
use std::path::PathBuf;

pub struct Paths {
    pub engine_dir: PathBuf,
    pub yaml: PathBuf,
    pub env: PathBuf,
    pub history: PathBuf,
    pub engine: String, // address of the model server, on this machine only
}

impl Paths {
    pub fn new() -> Paths {
        let home = PathBuf::from(env::var("HOME").unwrap_or_default());
        let engine_dir = home.join("engine_trials");
        Paths {
            yaml: home.join(".config/sarissio/sarissio-engine.yaml"),
            env: home.join(".config/sarissio/sarissio-gateway.env"),
            history: home.join(".local/share/sarissio/history"), // outside the synced source
            engine_dir,
            engine: env::var("STUDIO_ENGINE").unwrap_or_else(|_| "127.0.0.1:25603".into()),
        }
    }
}
