//! What each address does once the request has passed the gate in `server`.

use std::time::Duration;

use sarissio_common::install::STUDIO;

use super::jobs::{lock, queue_json};
use super::pool::pool;
use super::App;
use crate::auth::Auth;
use crate::jv::{self, text, Json};
use crate::knowledge;
use crate::studio::Remote;
use crate::sync;

/// What the app on your computer passes to the server, and the command that answers it there.
pub(crate) const SYNC_ACTIONS: [&str; 10] = [
    "sync",
    "sync-set",
    "sync-options",
    "sync-key",
    "history-key",
    "map",
    "search",
    "read",
    "asks",
    "turn",
];

/// Make or remove the key agents read the history with, or say whether there is one.
pub(crate) fn history_key(auth: &Auth, body: &Json) -> Result<Json, String> {
    match text(body, "do") {
        "new" => auth.new_history_key().map(|key| jv::obj([("key", jv::s(key))])),
        "remove" => auth.remove_history_key().map(|()| jv::obj([("on", Json::Bool(false))])),
        _ => Ok(jv::obj([("on", Json::Bool(auth.has_history_key()))])),
    }
}

impl App {
    pub(crate) fn on_server(&self, remote: &Remote, action: &str, body: &Json) -> Json {
        match remote.run(
            &format!("{STUDIO} sync-admin {action}"),
            jv::out(body),
            Duration::from_secs(60),
        ) {
            Ok(out) => Json::parse(&out).unwrap_or_else(|| jv::error("Cannot reach the server: bad answer")),
            Err(e) => jv::error(e),
        }
    }

    pub(crate) fn route(&self, path: &str, body: &Json) -> Option<Result<Json, String>> {
        if let (false, Some(remote)) = (self.server, &self.remote) {
            if let Some(action) = path.strip_prefix("/api/").filter(|a| SYNC_ACTIONS.contains(a)) {
                return Some(Ok(self.on_server(remote, action, body)));
            }
        }
        Some(match path {
            "/api/apply" => Ok(self.apply(body)),
            "/api/jobs-close" => Ok(self.close_job(body)),
            "/api/sync-key" => self.auth.new_sync_key().map(|key| jv::obj([("key", jv::s(key))])),
            "/api/history-key" => history_key(&self.auth, body),
            "/api/setup-done" => self.auth.finish_setup().map(|()| jv::obj([])),
            "/api/jobs" => Ok(queue_json(&self.queue.lock().unwrap_or_else(|e| e.into_inner()))),
            "/api/studio" if text(body, "action") == "apply" => Ok(jv::error("Changes are applied through the queue.")),
            "/api/studio" => Ok(match &self.remote {
                Some(remote) => remote.call(text(body, "action"), body.get("args")),
                None => jv::error("Start the app with --ssh to manage the server."),
            }),
            "/api/search" | "/api/map" | "/api/read" | "/api/asks" | "/api/turn" => {
                pool(&self.history, path.trim_start_matches("/api/"), body)
            }
            "/api/known" => knowledge::counts(&self.history.claude),
            "/api/project" => knowledge::page(&self.history.claude, text(body, "project")),
            "/api/fact" => knowledge::change(&self.history.claude, text(body, "project"), body),
            "/api/study" => Ok(self.start_study(body)),
            "/api/projects" => self
                .history
                .claude
                .projects()
                .map(|projects| jv::obj([("projects", Json::Array(projects)), ("job", lock(&self.job).json())])),
            "/api/import" => Ok(self.start_import(body)),
            "/api/progress" => Ok(lock(&self.job).json()),
            "/api/sync" => sync::overview(&self.history.claude),
            "/api/sync-set" => sync::choose(&self.history.claude, body),
            "/api/sync-options" => sync::options(&self.history.claude, body),
            "/api/delete" => {
                let job = lock(&self.job);
                if job.running {
                    Ok(jv::error("Wait for the import to finish."))
                } else {
                    self.history.claude.delete(text(body, "project")).map(|()| jv::obj([]))
                }
            }
            _ => return None,
        })
    }
}
