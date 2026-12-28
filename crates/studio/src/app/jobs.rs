//! Work that takes long: an import, and settings changes waiting their turn.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use super::App;
use crate::jv::{self, list, Json};
use crate::studio::Remote;

#[derive(Default, Clone)]
pub(crate) struct Job {
    pub(crate) running: bool,
    pub(crate) done: usize,
    pub(crate) total: usize,
    pub(crate) added: i64,
    pub(crate) error: String,
    /// For a reading of chats: the project, the chat at hand and when it began.
    pub(crate) project: String,
    pub(crate) chat: String,
    pub(crate) chat_at: usize,
    pub(crate) chats: usize,
    pub(crate) since: Option<Instant>,
    /// The person asked to stop; and how long it took once it ended.
    pub(crate) stop: bool,
    pub(crate) took: u64,
}

impl Job {
    pub(crate) fn json(&self) -> Json {
        jv::obj([
            ("running", Json::Bool(self.running)),
            ("done", jv::n(self.done)),
            ("total", jv::n(self.total)),
            ("added", jv::n(self.added)),
            ("error", jv::s(self.error.clone())),
            ("project", jv::s(self.project.clone())),
            ("chat", jv::s(self.chat.clone())),
            ("chatAt", jv::n(self.chat_at)),
            ("chats", jv::n(self.chats)),
            ("stop", Json::Bool(self.stop)),
            (
                "seconds",
                jv::n(if self.running {
                    self.since.map_or(0, |s| s.elapsed().as_secs())
                } else {
                    self.took
                }),
            ),
        ])
    }
}

/// A settings change waiting for, or having, its turn.
pub(crate) struct Apply {
    pub(crate) id: u64,
    pub(crate) args: Json,
    pub(crate) state: &'static str,
    pub(crate) message: String,
    pub(crate) since: Instant,
}

#[derive(Default)]
pub(crate) struct Queue {
    pub(crate) jobs: Vec<Apply>,
    pub(crate) working: bool,
    pub(crate) last: u64,
}

pub(crate) fn queue_json(queue: &Queue) -> Json {
    let jobs = queue.jobs.iter().map(|j| {
        jv::obj([
            ("id", jv::n(j.id)),
            ("args", j.args.clone()),
            ("state", jv::s(j.state)),
            ("message", jv::s(j.message.clone())),
            ("seconds", jv::n(j.since.elapsed().as_secs())),
        ])
    });
    jv::obj([("jobs", Json::Array(jobs.collect()))])
}

/// What the helper's answer means for the person.
pub(super) fn outcome(result: &Json) -> (&'static str, String) {
    let yes = |key: &str| matches!(result.get(key), Some(Json::Bool(true)));
    if let Some(error) = result.get("error").and_then(Json::as_str) {
        return ("failed", error.to_owned());
    }
    if result.get("busy").is_some() {
        return ("busy", "Requests are running. Applying now cuts them off.".into());
    }
    if !yes("restored") {
        let number = |key: &str| match result.get(key) {
            Some(Json::Number(n)) => n.parse::<i64>().ok(),
            _ => None,
        };
        if let (Some(seqs), Some(context)) = (number("seqs"), number("context")) {
            let k = context / 1024;
            return (
                "done",
                format!("Applied with {seqs} agents and {k}k context: the model did not fit with more."),
            );
        }
        return ("done", "Applied.".into());
    }
    if !yes("ok") {
        return (
            "failed",
            "The engine did not start, even with the previous settings. Check the logs.".into(),
        );
    }
    if yes("rehearsed") {
        (
            "done",
            "Rollback test passed: the old settings are back and running.".into(),
        )
    } else if yes("gateway") {
        (
            "restored",
            "The gateway did not answer with these settings. The previous ones are back.".into(),
        )
    } else {
        (
            "restored",
            "The engine did not work with these settings, and the previous ones are back. A model too big for the card can stall while loading; the engine log says more."
                .into(),
        )
    }
}

/// Run what is queued, one at a time, until nothing waits.
fn work(queue: Arc<Mutex<Queue>>, remote: Arc<Remote>) {
    loop {
        let (id, args) = {
            let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
            let Some(job) = queue.jobs.iter_mut().find(|j| j.state == "queued") else {
                queue.working = false;
                return;
            };
            (job.state, job.since) = ("running", Instant::now());
            (job.id, job.args.clone())
        };
        let (state, message) = outcome(&remote.call("apply", Some(&args)));
        let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(job) = queue.jobs.iter_mut().find(|j| j.id == id) {
            (job.state, job.message, job.since) = (state, message, Instant::now());
        }
    }
}

pub(crate) fn lock(job: &Mutex<Job>) -> MutexGuard<'_, Job> {
    job.lock().unwrap_or_else(|e| e.into_inner())
}

impl App {
    pub(crate) fn start_import(&self, body: &Json) -> Json {
        let names: Vec<String> = list(body, "projects")
            .iter()
            .filter_map(Json::as_str)
            .map(String::from)
            .collect();
        if names.is_empty() {
            return jv::error("Pick at least one project.");
        }
        let now = {
            let mut job = lock(&self.job);
            if job.running {
                return jv::error("An import is already running.");
            }
            *job = Job {
                running: true,
                ..Job::default()
            };
            job.json()
        };
        let (job, store) = (self.job.clone(), self.history.claude.clone());
        std::thread::spawn(move || {
            let done = std::panic::catch_unwind(|| {
                store.import(&names, |done, total| {
                    let mut job = lock(&job);
                    (job.done, job.total) = (done, total);
                })
            });
            let mut job = lock(&job);
            match done {
                Ok(Ok(added)) => job.added = added,
                Ok(Err(e)) => job.error = e, // shown on the page
                Err(_) => job.error = "the import stopped unexpectedly".into(),
            }
            job.running = false;
        });
        now
    }

    /// Read a project's new chats in the background; `/api/progress` says how far it is.
    pub(crate) fn start_study(&self, body: &Json) -> Json {
        let project = crate::jv::text(body, "project").to_owned();
        if crate::jv::text(body, "do") == "stop" {
            let mut job = lock(&self.job);
            job.stop = job.running && job.project == project;
            return job.json();
        }
        let now = {
            let mut job = lock(&self.job);
            if job.running {
                return jv::error("Something is already running.");
            }
            *job = Job {
                running: true,
                project: project.clone(),
                since: Some(Instant::now()),
                ..Job::default()
            };
            job.json()
        };
        let (job, store) = (self.job.clone(), self.history.claude.clone());
        std::thread::spawn(move || {
            let done = std::panic::catch_unwind(|| {
                crate::knowledge::study(&store, &project, |step| {
                    let mut job = lock(&job);
                    (job.done, job.total, job.added) = (step.done, step.total, step.added);
                    (job.chat_at, job.chats) = (step.chat_at, step.chats);
                    job.chat.clone_from(&step.chat);
                    !job.stop
                })
            });
            let mut job = lock(&job);
            job.took = job.since.map_or(0, |s| s.elapsed().as_secs());
            match done {
                Ok(Ok(added)) => job.added = added,
                Ok(Err(e)) => job.error = e,
                Err(_) => job.error = "reading the chats stopped unexpectedly".into(),
            }
            job.running = false;
        });
        now
    }

    /// Forget a finished change, so that it stays closed after a reload.
    pub(crate) fn close_job(&self, body: &Json) -> Json {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(id) = body.get("id") {
            queue
                .jobs
                .retain(|j| matches!(j.state, "queued" | "running") || jv::n(j.id) != *id);
        }
        queue_json(&queue)
    }

    /// Add a change to the queue; it is applied in turn while the app stays usable.
    pub(crate) fn apply(&self, body: &Json) -> Json {
        let Some(remote) = self.remote.clone() else {
            return jv::error("Start the app with --ssh to manage the server.");
        };
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if queue.jobs.iter().filter(|j| j.state == "queued").count() >= 5 {
            return jv::error("Five changes are already waiting.");
        }
        // A newer change answers the question an older one was waiting on.
        queue.jobs.retain(|j| j.state != "busy");
        queue.last += 1;
        let job = Apply {
            id: queue.last,
            args: body.clone(),
            state: "queued",
            message: String::new(),
            since: Instant::now(),
        };
        queue.jobs.push(job);
        // Finished ones are dropped, oldest first.
        while queue.jobs.len() > 10 && !matches!(queue.jobs[0].state, "queued" | "running") {
            queue.jobs.remove(0);
        }
        if !queue.working {
            queue.working = true;
            let shared = self.queue.clone();
            std::thread::spawn(move || work(shared, remote));
        }
        queue_json(&queue)
    }
}
