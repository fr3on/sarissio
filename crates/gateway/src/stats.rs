//! What the gateway has seen lately. Counts and timings only: no message text is kept.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use sarissio_common::json::Json;

use crate::rewrite::Report;

const KEPT: usize = 20;

pub struct Chat {
    pub(crate) at: Instant,
    pub(crate) report: Report,
    pub(crate) first_byte: Option<Duration>,
    pub(crate) total: Duration,
    pub(crate) ok: bool,
}

/// A request being answered now.
pub(crate) struct Active {
    pub(crate) since: Instant,
    pub(crate) removed: usize,
    pub(crate) messages: usize,
    pub(crate) context: usize,
    pub(crate) writing: bool,
}

#[derive(Default)]
pub struct Stats {
    pub(crate) active: BTreeMap<u64, Active>,
    started: u64,
    pub(crate) chats: u64,
    pub(crate) recent: VecDeque<Chat>,
}

impl Stats {
    /// Note a request as in progress; returns the number to `finish` it with.
    pub fn start(&mut self, report: &Report) -> u64 {
        self.started += 1;
        let active = Active {
            since: Instant::now(),
            removed: report.thoughts_dropped + report.repeats_dropped,
            messages: report.messages,
            context: report.estimate,
            writing: false,
        };
        self.active.insert(self.started, active);
        self.started
    }

    /// The first of the answer has arrived.
    pub fn writing(&mut self, id: u64) {
        if let Some(active) = self.active.get_mut(&id) {
            active.writing = true;
        }
    }

    pub fn finish(&mut self, id: u64) {
        self.active.remove(&id);
    }

    pub fn record(&mut self, report: Report, first_byte: Option<Duration>, total: Duration, ok: bool) {
        self.chats += 1;
        self.recent.truncate(KEPT - 1);
        self.recent.push_front(Chat {
            at: Instant::now(),
            report,
            first_byte,
            total,
            ok,
        });
    }
}

/// A finished request, as the history keeps it.
pub fn entry(
    path: &str,
    report: Option<&Report>,
    first_byte: Option<Duration>,
    total: Duration,
    ok: bool,
) -> Vec<(&'static str, Json)> {
    let number = |n: String| Json::Number(n);
    let mut fields = vec![
        ("path", Json::String(path.to_owned())),
        (
            "first",
            first_byte.map_or(Json::Null, |d| number(format!("{:.2}", d.as_secs_f64()))),
        ),
        ("total", number(format!("{:.2}", total.as_secs_f64()))),
        ("ok", Json::Bool(ok)),
    ];
    if let Some(r) = report {
        fields.push(("messages", number(r.messages.to_string())));
        fields.push(("context", number(r.estimate.to_string())));
        fields.push(("thoughts", number(r.thoughts_dropped.to_string())));
        fields.push(("repeats", number(r.repeats_dropped.to_string())));
    }
    fields
}
