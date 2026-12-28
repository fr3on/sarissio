//! Loading the model a request names. One model is in memory at a time, so a switch waits for
//! nothing to be running, and everyone who wants the new one waits for it.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use sarissio_common::json::Json;

use crate::lock;

/// The name agents use for whatever is loaded; the engine knows no other.
pub const SERVED: &str = "qwen4";

/// The name the list of models gives for whatever is loaded.
pub const LISTED: &str = "sarissio";

/// What the control helper says is on disk and in memory.
const ASK: Duration = Duration::from_secs(10);

pub struct Local {
    loaded: String,
    files: Vec<String>,
    abilities: Option<Json>,
}

impl Local {
    /// What the model of this name takes and can do, as far as its card says, under the
    /// engine's own names.
    pub fn capabilities(&self, name: &str) -> Option<Json> {
        let card = self.abilities.as_ref()?.get(&format!("{name}.rad"))?;
        let has = |key: &str| Json::Bool(matches!(card.get(key), Some(Json::Bool(true))));
        Some(Json::Object(vec![
            ("tools".into(), Json::Bool(true)),
            ("reasoning".into(), has("reasoning")),
            ("image".into(), has("vision")),
            ("documents".into(), has("vision")),
        ]))
    }

    /// The name of the model now in memory.
    pub fn loaded_name(&self) -> Option<&str> {
        self.loaded.strip_suffix(".rad")
    }

    /// A model's name is its file's name without the ending.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.files.iter().filter_map(|f| f.strip_suffix(".rad"))
    }

    pub fn file(&self, name: &str) -> Option<&str> {
        let file = self.files.iter().find(|f| f.strip_suffix(".rad") == Some(name));
        file.map(String::as_str)
    }
}

#[derive(Default)]
struct State {
    running: usize,
    switching: Option<String>,
    /// Counts finished switches, and keeps why the last one failed.
    done: u64,
    failed: Option<String>,
}

pub struct Models {
    control: String,
    state: Mutex<State>,
    changed: Condvar,
}

/// A request that is using the loaded model, for as long as it lives.
pub struct Hold<'a>(&'a Models);

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        lock(&self.0.state).running -= 1;
    }
}

impl Models {
    pub fn new(control: String) -> Self {
        Self {
            control,
            state: Mutex::default(),
            changed: Condvar::new(),
        }
    }

    fn ask(&self, action: &str, input: &str) -> Result<Json, String> {
        let failed = |e: std::io::Error| format!("cannot run the control helper: {e}");
        let mut child = Command::new(&self.control)
            .arg(action)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(failed)?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input.as_bytes()).map_err(failed)?;
        }
        let mut stdout = child.stdout.take().ok_or("the control helper gave no answer")?;
        let (send, receive) = mpsc::channel();
        thread::spawn(move || {
            let mut out = Vec::new();
            let _ = stdout.read_to_end(&mut out);
            let _ = send.send(out);
        });
        // Loading a model takes as long as it takes; asking what there is does not.
        let out = if action == "apply" {
            receive.recv().ok()
        } else {
            receive.recv_timeout(ASK).ok()
        };
        let Some(out) = out else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the control helper did not answer".into());
        };
        child.wait().map_err(failed)?;
        let answer = Json::parse(String::from_utf8_lossy(&out).trim());
        let answer = answer.ok_or("the control helper gave no answer")?;
        match answer.get("error").and_then(Json::as_str) {
            Some(error) => Err(error.to_owned()),
            None => Ok(answer),
        }
    }

    /// Read every time: the web app can load another model at any moment.
    pub fn local(&self) -> Result<Local, String> {
        let answer = self.ask("models", "{}")?;
        let text = |v: &Json| v.as_str().map(str::to_owned);
        Ok(Local {
            loaded: answer.get("loaded").and_then(text).unwrap_or_default(),
            files: match answer.get("models") {
                Some(Json::Array(list)) => list.iter().filter_map(text).collect(),
                _ => Vec::new(),
            },
            abilities: answer.get("abilities").cloned(),
        })
    }

    fn load(&self, file: &str) -> Result<(), String> {
        let settings = Json::Object(vec![("model".into(), Json::String(file.into()))]);
        let mut input = String::new();
        Json::Object(vec![
            ("settings".into(), settings),
            ("keep_stopped".into(), Json::Bool(true)),
        ])
        .write(&mut input);
        let answer = self.ask("apply", &input)?;
        if answer.get("busy").is_some() {
            return Err("the model server is answering another request; try again when it is done".into());
        }
        // "restored" means the new model did not work, even where "ok" is true.
        if answer.get("restored").is_some() || answer.get("ok") != Some(&Json::Bool(true)) {
            return Err("that model did not start, so the one before it was put back".into());
        }
        Ok(())
    }

    /// Wait for the right to use the model, loading `file` first if it is asked for.
    pub fn enter(&self, file: Option<&str>) -> Result<Hold<'_>, String> {
        let mut state = lock(&self.state);
        loop {
            if let Some(next) = state.switching.clone() {
                if file.is_some_and(|f| f != next) {
                    return Err("another model is being loaded; try again in a moment".into());
                }
                let before = state.done;
                while state.done == before {
                    state = self.changed.wait(state).unwrap_or_else(|p| p.into_inner());
                }
                if let (Some(_), Some(why)) = (file, &state.failed) {
                    return Err(why.clone());
                }
                continue;
            }
            let Some(file) = file else { break };
            // Asking runs a program: every other request must not wait on the lock for it.
            let before = state.done;
            drop(state);
            let loaded = self.local().map(|l| l.loaded);
            state = lock(&self.state);
            if state.switching.is_some() || state.done != before {
                continue; // the answer may be out of date
            }
            if loaded? == file {
                break;
            }
            if state.running > 0 {
                return Err(
                    "cannot change the model while another request is running; try again when it is done".into(),
                );
            }
            state.switching = Some(file.to_owned());
            drop(state);
            eprintln!("loading {file}");
            let loaded = self.load(file);
            state = lock(&self.state);
            state.switching = None;
            state.done += 1;
            state.failed = loaded.as_ref().err().cloned();
            self.changed.notify_all();
            loaded?;
            break;
        }
        state.running += 1;
        Ok(Hold(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;
    use std::time::Instant;

    #[test]
    fn a_slow_helper_does_not_hold_up_other_requests() {
        let helper = std::env::temp_dir().join(format!("sarissio-slow-helper-{}", std::process::id()));
        std::fs::write(&helper, "#!/bin/sh\nsleep 3\necho '{\"loaded\":\"a.rad\"}'\n").unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let models = Arc::new(Models::new(helper.display().to_string()));
        let held = models.enter(None).unwrap();
        let other = Arc::clone(&models);
        let asking = thread::spawn(move || other.enter(Some("a.rad")).map(drop));
        thread::sleep(Duration::from_millis(500));
        let start = Instant::now();
        drop(models.enter(None).unwrap());
        drop(held);
        assert!(start.elapsed() < Duration::from_secs(1));
        asking.join().unwrap().unwrap();
        std::fs::remove_file(helper).unwrap();
    }
}
