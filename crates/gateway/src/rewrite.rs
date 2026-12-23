//! What the gateway changes in a chat request, and why.
//!
//! The model's server can reuse its work only for an unchanged prefix, so every
//! change here is made once and then repeated identically on later requests.
//!
//! - Effort is pinned: it is written in the first line of the prompt, so
//!   changing it re-reads the whole conversation.
//! - Past a size threshold, thinking and repeated tool output from before the
//!   last user message are dropped. The cut point then stays where it is until
//!   moving it again would free a tenth of the context.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use sarissio_common::json::Json;

/// Rough size of an image in tokens; its base64 text says nothing about it.
const IMAGE_TOKENS: usize = 1500;
/// Shorter repeated outputs are not worth replacing.
const MIN_REPEAT: usize = 400;
/// Share of the context a new cut must free.
const MIN_SAVING: f64 = 0.1;
const REPEATED: &str = "[same output as a later tool call]";

pub struct Options {
    pub context: usize,
    /// Prune when the estimate passes this share of the context.
    pub threshold: f64,
    pub pin_effort: bool,
}

/// Conversations remembered at once; the least recently used goes first.
const MAX_CONVERSATIONS: usize = 64;

#[derive(Default)]
struct Conversation {
    effort: Option<Json>,
    /// Messages before this index are pruned.
    cut: usize,
    used: u64,
}

#[derive(Default)]
pub struct Rewriter {
    conversations: HashMap<u64, Conversation>,
    /// Counts requests, to know which conversation was used last.
    clock: u64,
}

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub messages: usize,
    pub estimate: usize,
    pub cut: usize,
    pub thoughts_dropped: usize,
    pub repeats_dropped: usize,
    pub effort_pinned: bool,
}

fn text_of(content: Option<&Json>) -> String {
    match content {
        Some(Json::String(s)) => s.clone(),
        Some(Json::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Json::as_str))
            .collect(),
        _ => String::new(),
    }
}

/// Estimated tokens: about 3.5 characters each.
fn estimate(value: &Json) -> usize {
    fn chars(v: &Json) -> usize {
        match v {
            Json::String(s) if s.starts_with("data:") => IMAGE_TOKENS * 7 / 2,
            Json::String(s) => s.chars().count(),
            Json::Array(items) => items.iter().map(chars).sum(),
            Json::Object(fields) => fields.iter().map(|f| chars(&f.1)).sum(),
            _ => 4,
        }
    }
    chars(value) * 2 / 7
}

/// How large a request is, for the live list, where it is passed on unchanged.
pub fn measure(request: &Json) -> Report {
    let messages = match request.get("messages").or_else(|| request.get("input")) {
        Some(Json::Array(items)) => items.len(),
        _ => 1,
    };
    Report {
        messages,
        estimate: estimate(request),
        ..Report::default()
    }
}

fn role(message: &Json) -> &str {
    message.get("role").and_then(Json::as_str).unwrap_or("")
}

/// What tells conversations apart: how they open, up to the first answer.
/// Chats often start with the same words ("hi"), but not the same reply too.
/// `None` until there is a reply, when there is nothing to remember yet.
fn key_of(messages: &[Json]) -> Option<u64> {
    let answer = messages.iter().position(|m| role(m) == "assistant")?;
    let mut hasher = DefaultHasher::new();
    let mut part = String::new();
    for message in &messages[..=answer] {
        role(message).hash(&mut hasher);
        // Not the thinking: clients may or may not send it back.
        for field in ["content", "tool_calls"] {
            part.clear();
            if let Some(value) = message.get(field) {
                value.write(&mut part);
            }
            part.hash(&mut hasher);
        }
    }
    Some(hasher.finish())
}

fn prune(messages: &mut [Json], cut: usize, report: &mut Report) {
    let mut seen: HashSet<String> = HashSet::new();
    // Backwards, so the latest copy of an output is the one kept.
    for message in messages[..cut].iter_mut().rev() {
        for field in ["reasoning_content", "reasoning"] {
            report.thoughts_dropped += usize::from(message.remove(field));
        }
        if role(message) == "tool" {
            let Some(content) = message.get("content") else {
                continue;
            };
            if text_of(Some(content)).len() < MIN_REPEAT {
                continue;
            }
            // The whole content: equal text can come with different images.
            let mut whole = String::new();
            content.write(&mut whole);
            if !seen.insert(whole) {
                message.set("content", Json::String(REPEATED.into()));
                report.repeats_dropped += 1;
            }
        }
    }
}

/// The history pruned up to `cut`, what was removed, and its estimated size.
fn pruned(messages: &[Json], cut: usize) -> (Vec<Json>, Report) {
    let mut out = messages.to_vec();
    let mut report = Report {
        messages: messages.len(),
        cut,
        ..Report::default()
    };
    prune(&mut out, cut, &mut report);
    report.estimate = out.iter().map(estimate).sum();
    (out, report)
}

impl Rewriter {
    /// Edit a chat completion request in place.
    pub fn apply(&mut self, request: &mut Json, options: &Options) -> Option<Report> {
        let Some(Json::Array(messages)) = request.get("messages") else {
            return None;
        };
        let key = key_of(messages);
        let mut fresh = Conversation::default();
        let conversation = match key {
            Some(key) => {
                self.clock += 1;
                if !self.conversations.contains_key(&key) && self.conversations.len() >= MAX_CONVERSATIONS {
                    let oldest = self.conversations.iter().min_by_key(|c| c.1.used);
                    if let Some(oldest) = oldest.map(|c| *c.0) {
                        self.conversations.remove(&oldest);
                    }
                }
                let conversation = self.conversations.entry(key).or_default();
                conversation.used = self.clock;
                conversation
            }
            // The first request of a chat: nothing has been sent before it.
            None => &mut fresh,
        };
        // A cut is never past the last user message; if it is, the history is not
        // the one it was made for.
        let last_user = messages.iter().rposition(|m| role(m) == "user").unwrap_or(0);
        if conversation.cut > last_user {
            conversation.cut = 0;
        }

        let (mut out, mut report) = pruned(messages, conversation.cut);
        let limit = (options.context as f64 * options.threshold) as usize;
        let mut moved = false;
        if report.estimate > limit && last_user > conversation.cut {
            let (next, next_report) = pruned(messages, last_user);
            // Moving the cut costs a re-read, so it has to free enough room.
            let saved = report.estimate.saturating_sub(next_report.estimate);
            if saved >= (options.context as f64 * MIN_SAVING) as usize {
                conversation.cut = last_user;
                (out, report) = (next, next_report);
                moved = true;
            }
        }

        if options.pin_effort {
            // Kept between requests, so only a short word is remembered.
            let effort = request
                .get("reasoning_effort")
                .filter(|e| e.as_str().is_some_and(|e| e.len() <= 16));
            if let Some(now) = effort.cloned() {
                match &conversation.effort {
                    // A re-read is being paid anyway, so take the new choice.
                    Some(first) if *first != now && !moved => {
                        request.set("reasoning_effort", first.clone());
                        report.effort_pinned = true;
                    }
                    _ => conversation.effort = Some(now),
                }
            }
        }
        request.set("messages", Json::Array(out));
        Some(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(context: usize) -> Options {
        Options {
            context,
            threshold: 0.5,
            pin_effort: true,
        }
    }

    fn request(effort: &str, turns: usize) -> Json {
        let big = "x".repeat(1000);
        let mut messages = vec![r#"{"role":"system","content":"s"}"#.to_owned()];
        for i in 0..turns {
            messages.push(format!(r#"{{"role":"user","content":"question {i}"}}"#));
            messages.push(r#"{"role":"assistant","content":"","reasoning_content":"hmm"}"#.into());
            messages.push(format!(r#"{{"role":"tool","content":"{big}"}}"#));
        }
        let body = format!(
            r#"{{"reasoning_effort":"{effort}","messages":[{}]}}"#,
            messages.join(",")
        );
        Json::parse(&body).unwrap()
    }

    #[test]
    fn small_conversations_are_untouched() {
        let mut body = request("high", 2);
        let before = body.clone();
        let report = Rewriter::default().apply(&mut body, &options(1_000_000)).unwrap();
        assert_eq!((report.cut, body), (0, before));
    }

    #[test]
    fn prunes_once_and_then_stays_put() {
        let mut rewriter = Rewriter::default();
        let mut body = request("high", 3);
        let first = rewriter.apply(&mut body, &options(1500)).unwrap();
        // Cut at the third user message: two thoughts, one repeated output.
        assert_eq!((first.cut, first.thoughts_dropped, first.repeats_dropped), (7, 2, 1));
        let mut later = request("high", 4);
        let second = rewriter.apply(&mut later, &options(1_000_000)).unwrap();
        assert_eq!(second.cut, 7);
        let (Some(Json::Array(a)), Some(Json::Array(b))) = (body.get("messages"), later.get("messages")) else {
            panic!("no messages");
        };
        assert_eq!(a[..7], b[..7], "the pruned prefix must not change");
    }

    #[test]
    fn little_to_save_leaves_the_prefix_alone() {
        let mut rewriter = Rewriter::default();
        let first = rewriter.apply(&mut request("high", 3), &options(1500)).unwrap();
        // Still over the limit, but one more turn frees under a tenth of it.
        let next = rewriter
            .apply(&mut request("high", 4), &options(5000))
            .map(|r| (r.cut, r.estimate > 2500));
        assert_eq!(next, Some((first.cut, false)));
        let mut tight = options(5000);
        tight.threshold = 0.1;
        let held = rewriter.apply(&mut request("high", 4), &tight).unwrap();
        assert_eq!(held.cut, first.cut);
    }

    #[test]
    fn a_cut_from_a_longer_history_is_forgotten() {
        let mut rewriter = Rewriter::default();
        rewriter.apply(&mut request("high", 3), &options(1500));
        let report = rewriter.apply(&mut request("high", 2), &options(1_000_000)).unwrap();
        assert_eq!(report.cut, 0);
    }

    #[test]
    fn a_new_conversation_starts_fresh() {
        let mut rewriter = Rewriter::default();
        rewriter.apply(&mut request("xhigh", 2), &options(1_000_000));
        let text = r#"{"reasoning_effort":"low","messages":[{"role":"system","content":"s"},{"role":"user","content":"question 0"}]}"#;
        let mut body = Json::parse(text).unwrap();
        let report = rewriter.apply(&mut body, &options(1_000_000)).unwrap();
        assert!(!report.effort_pinned);
        assert_eq!(body.get("reasoning_effort").unwrap().as_str(), Some("low"));
    }

    #[test]
    fn other_chats_leave_a_long_one_alone() {
        let mut rewriter = Rewriter::default();
        let mut long = request("high", 3);
        rewriter.apply(&mut long, &options(1500));
        for first in ["another question", "Write a title for this chat"] {
            let text = format!(
                r#"{{"reasoning_effort":"low","messages":[{{"role":"system","content":"t"}},{{"role":"user","content":"{first}"}}]}}"#
            );
            rewriter.apply(&mut Json::parse(&text).unwrap(), &options(1500));
        }
        let mut again = request("high", 3);
        rewriter.apply(&mut again, &options(1500));
        assert_eq!(long, again);
    }

    /// The same opening words, told apart by the reply.
    fn chat(reply: &str, turns: usize) -> Json {
        let mut body = request("high", turns);
        let Some(Json::Array(mut messages)) = body.get("messages").cloned() else {
            panic!("no messages");
        };
        messages[2].set("content", Json::String(reply.into()));
        body.set("messages", Json::Array(messages));
        body
    }

    #[test]
    fn chats_that_open_alike_are_kept_apart() {
        let mut rewriter = Rewriter::default();
        let mut long = chat("one", 3);
        rewriter.apply(&mut long, &options(1500));
        rewriter.apply(&mut chat("two", 1), &options(1500));
        let mut again = chat("one", 3);
        let report = rewriter.apply(&mut again, &options(1500)).unwrap();
        assert_eq!((report.cut, again), (7, long));
    }

    #[test]
    fn old_conversations_are_dropped() {
        let mut rewriter = Rewriter::default();
        for i in 0..MAX_CONVERSATIONS * 2 {
            rewriter.apply(&mut chat(&i.to_string(), 1), &options(1_000_000));
        }
        assert_eq!(rewriter.conversations.len(), MAX_CONVERSATIONS);
    }

    #[test]
    fn effort_is_never_added() {
        let mut rewriter = Rewriter::default();
        rewriter.apply(&mut request("xhigh", 1), &options(1_000_000));
        let mut body = request("high", 2);
        body.remove("reasoning_effort");
        rewriter.apply(&mut body, &options(1_000_000));
        assert_eq!(body.get("reasoning_effort"), None);
    }

    #[test]
    fn effort_stays_what_it_first_was() {
        let mut rewriter = Rewriter::default();
        rewriter.apply(&mut request("xhigh", 1), &options(1_000_000));
        let mut body = request("high", 2);
        let report = rewriter.apply(&mut body, &options(1_000_000)).unwrap();
        assert!(report.effort_pinned);
        assert_eq!(body.get("reasoning_effort").unwrap().as_str(), Some("xhigh"));
    }
}
