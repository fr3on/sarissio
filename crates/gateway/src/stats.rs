//! What the gateway has seen lately. Counts and timings only: no message text is kept.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use sarissio_common::json::Json;

use crate::rewrite::Report;
use crate::usage::Usage;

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
    pub(crate) agent: String,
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
    /// Advice added under errors since the start.
    pub(crate) hints: u64,
    pub(crate) recent: VecDeque<Chat>,
    /// Questions for the decision model: how many now, how many in all, and the last answer.
    pub(crate) deciding: u64,
    pub(crate) decisions: u64,
    pub(crate) decided: Option<Instant>,
    pub(crate) watched: VecDeque<Watched>,
}

/// A command the model asked for, and what was made of it.
pub struct Watched {
    pub(crate) at: Instant,
    pub(crate) command: String,
    pub(crate) score: Option<f64>,
    pub(crate) secrets: bool,
    pub(crate) flagged: bool,
}

impl Stats {
    /// Note a request as in progress; returns the number to `finish` it with.
    pub fn start(&mut self, agent: String, report: &Report) -> u64 {
        self.started += 1;
        let active = Active {
            agent,
            since: Instant::now(),
            removed: report.thoughts_dropped + report.repeats_dropped,
            messages: report.messages,
            context: report.estimate,
            writing: false,
        };
        self.active.insert(self.started, active);
        self.started
    }

    pub fn deciding(&mut self) {
        self.deciding += 1;
    }

    pub fn decided(&mut self, ok: bool) {
        self.deciding = self.deciding.saturating_sub(1);
        if ok {
            self.decisions += 1;
            self.decided = Some(Instant::now());
        }
    }

    pub fn saw(&mut self, command: String, score: Option<f64>, secrets: bool, flagged: bool) {
        self.watched.truncate(19);
        self.watched.push_front(Watched {
            at: Instant::now(),
            command,
            score,
            secrets,
            flagged,
        });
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
        self.hints += report.hints as u64;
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

/// The program that asked, as its `User-Agent` names it.
pub fn agent(headers: &[String]) -> String {
    let value = headers.iter().find_map(|h| {
        let (name, value) = h.split_once(':')?;
        name.eq_ignore_ascii_case("user-agent").then(|| value.trim())
    });
    let value = value.unwrap_or_default();
    let low = value.to_ascii_lowercase();
    let known = [
        ("opencode", "opencode"),
        ("codex", "Codex"),
        ("claude-cli", "Claude Code"),
    ];
    if let Some((_, name)) = known.iter().find(|(mark, _)| low.contains(mark)) {
        return (*name).to_owned();
    }
    let first: String = value
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || "._-".contains(*c))
        .take(24)
        .collect();
    if first.is_empty() {
        "agent".to_owned()
    } else {
        first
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

/// What the answer itself said replaces the gateway's estimate, whichever engine gave it.
pub fn counted(fields: &mut Vec<(&'static str, Json)>, usage: &Usage, first_byte: Option<Duration>, total: Duration) {
    let (Some(context), Some(output)) = (usage.context(), usage.output) else {
        return;
    };
    fields.retain(|f| f.0 != "context" && (usage.streamed || f.0 != "first"));
    let number = |n: u64| Json::Number(n.to_string());
    fields.push(("context", number(context)));
    fields.push(("output", number(output)));
    for (name, value) in [("cached", usage.cached), ("reasoning", usage.reasoning)] {
        if let Some(value) = value {
            fields.push((name, number(value)));
        }
    }
    if !usage.finish.is_empty() {
        fields.push(("finish", Json::String(usage.finish.clone())));
    }
    // A whole answer arrives at once, so its speed is over all the time it took.
    let waited = if usage.streamed {
        first_byte.unwrap_or_default()
    } else {
        Duration::ZERO
    };
    let writing = total.saturating_sub(waited).as_secs_f64();
    if writing > 0.05 && output > 0 {
        fields.push(("speed", Json::Number(format!("{:.1}", output as f64 / writing))));
    }
}

#[cfg(test)]
mod tests {
    use super::agent;

    #[test]
    fn the_agent_is_named_from_its_user_agent() {
        for (header, name) in [
            ("User-Agent: opencode/1.2.3 ai-sdk/openai-compatible", "opencode"),
            ("user-agent: codex_exec/0.36.0 (Mac OS)", "Codex"),
            ("User-Agent: claude-cli/2.0 (external, cli)", "Claude Code"),
            ("User-Agent: curl/8.7.1", "curl"),
            ("Host: x", "agent"),
        ] {
            assert_eq!(agent(&[header.to_owned()]), name);
        }
    }
}
