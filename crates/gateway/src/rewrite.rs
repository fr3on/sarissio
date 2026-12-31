//! What the gateway changes in a chat request, and why.
//!
//! The same is done for the three APIs agents use: chat completions, Anthropic's messages
//! (Claude Code) and responses (Codex).
//!
//! The model's server can reuse its work only for an unchanged prefix, so every
//! change here is made once and then repeated identically on later requests.
//!
//! - Effort is pinned: it is written in the first line of the prompt, so
//!   changing it re-reads the whole conversation.
//! - Past a size threshold, older thinking and repeated tool output are dropped:
//!   what came before the last user message, or before the latest steps of a long
//!   task. The cut point then stays where it is until moving it again would free
//!   a tenth of the context.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use sarissio_common::json::Json;

use crate::hints;

/// Rough size of an image in tokens; its base64 text says nothing about it.
const IMAGE_TOKENS: usize = 1500;
/// Shorter repeated outputs are not worth replacing.
const MIN_REPEAT: usize = 400;
/// Share of the context a new cut must free.
const MIN_SAVING: f64 = 0.1;
const REPEATED: &str = "[same output as a later tool call]";
/// The same call with the same result this many times in a row is a loop.
/// The latest messages of a task keep their thinking.
const RECENT: usize = 20;
const LOOP: usize = 3;
const LOOPING: &str = "[sarissio: this exact call has now given this exact result three times or more. Do not repeat it; try something else, or say what is stopping you.]";
/// A reply shorter than this has no room to divide.
const MIN_CAPPED: u64 = 1024;

/// The shape a chat arrives in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Api {
    Chat,
    Anthropic,
    Responses,
}

impl Api {
    /// The shape of what is posted to `path`, if it is a chat.
    pub fn of(path: &str) -> Option<Api> {
        match path.split('?').next()? {
            p if p.ends_with("/chat/completions") => Some(Api::Chat),
            "/v1/messages" => Some(Api::Anthropic),
            "/v1/responses" => Some(Api::Responses),
            _ => None,
        }
    }

    /// Where the history is in a request.
    pub(crate) fn history(self) -> &'static str {
        match self {
            Api::Responses => "input",
            _ => "messages",
        }
    }

    /// A person speaking, not a tool's result handed back under the user's name.
    fn spoken_by_person(self, message: &Json) -> bool {
        role(message) == "user" && !(self == Api::Anthropic && blocks(message).iter().any(|b| kind(b) == "tool_result"))
    }
}

fn kind(value: &Json) -> &str {
    value.get("type").and_then(Json::as_str).unwrap_or("")
}

fn blocks(message: &Json) -> &[Json] {
    match message.get("content") {
        Some(Json::Array(blocks)) => blocks,
        _ => &[],
    }
}

fn is_thinking(block: &Json) -> bool {
    matches!(kind(block), "thinking" | "redacted_thinking")
}

pub struct Options {
    pub context: usize,
    /// Prune when the estimate passes this share of the context.
    pub threshold: f64,
    pub pin_effort: bool,
    /// Add a line of advice under errors agents were seen to repeat.
    pub hints: bool,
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
    /// The model server is SGLang, which takes some settings differently.
    pub sglang: bool,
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
    /// Results that were told the agent is going round in circles.
    pub loops: usize,
    /// Advice added under results the agent has just brought back.
    pub hints: usize,
}

/// Claude Code's tool search answers with `tool_reference` blocks, which the engine
/// refuses. Each becomes the same line of text on every request, so the prefix holds.
fn name_references(messages: &mut [Json]) {
    for message in messages {
        let Some(blocks) = field_mut(message, "content") else {
            continue;
        };
        let Json::Array(blocks) = blocks else { continue };
        for block in blocks.iter_mut().filter(|b| kind(b) == "tool_result") {
            let Some(Json::Array(parts)) = field_mut(block, "content") else {
                continue;
            };
            for part in parts.iter_mut().filter(|p| kind(p) == "tool_reference") {
                let name = part.get("tool_name").and_then(Json::as_str).unwrap_or("");
                *part = Json::Object(vec![
                    ("type".into(), Json::String("text".into())),
                    ("text".into(), Json::String(format!("Tool loaded: {name}"))),
                ]);
            }
        }
    }
}

fn field_mut<'a>(value: &'a mut Json, key: &str) -> Option<&'a mut Json> {
    match value {
        Json::Object(fields) => fields.iter_mut().find(|f| f.0 == key).map(|f| &mut f.1),
        _ => None,
    }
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
fn key_of(api: Api, messages: &[Json]) -> Option<u64> {
    let answer = messages
        .iter()
        .position(|m| role(m) == "assistant" || kind(m) == "function_call")?;
    let mut hasher = DefaultHasher::new();
    (api as u8).hash(&mut hasher);
    let mut part = String::new();
    // Not the thinking: clients may or may not send it back.
    for message in messages[..=answer].iter().filter(|m| kind(m) != "reasoning") {
        role(message).hash(&mut hasher);
        for field in ["content", "tool_calls", "name", "arguments"] {
            part.clear();
            match message.get(field) {
                // Claude Code moves its cache marks from one request to the next.
                Some(Json::Array(items)) if api == Api::Anthropic => {
                    for block in items.iter().filter(|b| !is_thinking(b)) {
                        let mut block = block.clone();
                        block.remove("cache_control");
                        block.write(&mut part);
                    }
                }
                Some(value) => value.write(&mut part),
                None => {}
            }
            part.hash(&mut hasher);
        }
    }
    Some(hasher.finish())
}

/// Replace a tool's output that a later call gave again.
fn drop_repeat(holder: &mut Json, field: &str, seen: &mut HashSet<String>, report: &mut Report) {
    let Some(content) = holder.get(field) else { return };
    if text_of(Some(content)).len() < MIN_REPEAT {
        return;
    }
    // The whole content: equal text can come with different images.
    let mut whole = String::new();
    content.write(&mut whole);
    if !seen.insert(whole) {
        holder.set(field, Json::String(REPEATED.into()));
        report.repeats_dropped += 1;
    }
}

fn prune(api: Api, messages: &mut [Json], cut: usize, report: &mut Report) {
    let mut seen: HashSet<String> = HashSet::new();
    // Backwards, so the latest copy of an output is the one kept.
    for message in messages[..cut].iter_mut().rev() {
        match api {
            Api::Chat => {
                for field in ["reasoning_content", "reasoning"] {
                    report.thoughts_dropped += usize::from(message.remove(field));
                }
                if role(message) == "tool" {
                    drop_repeat(message, "content", &mut seen, report);
                }
            }
            Api::Anthropic => {
                let Some(Json::Array(content)) = message.get("content") else {
                    continue;
                };
                let mut content = content.clone();
                if role(message) == "assistant" {
                    let before = content.len();
                    // A message is never left empty.
                    if !content.iter().all(is_thinking) {
                        content.retain(|b| !is_thinking(b));
                    }
                    report.thoughts_dropped += before - content.len();
                }
                for block in content.iter_mut().rev().filter(|b| kind(b) == "tool_result") {
                    drop_repeat(block, "content", &mut seen, report);
                }
                message.set("content", Json::Array(content));
            }
            Api::Responses => {
                if kind(message) == "function_call_output" {
                    drop_repeat(message, "output", &mut seen, report);
                }
            }
        }
    }
}

/// The history pruned up to `cut`, what was removed, and its estimated size.
fn pruned(api: Api, messages: &[Json], cut: usize) -> (Vec<Json>, Report) {
    let mut out = messages.to_vec();
    let mut report = Report {
        messages: messages.len(),
        cut,
        ..Report::default()
    };
    prune(api, &mut out, cut, &mut report);
    // A thought is an item of its own in a response's history; it goes last, so that the
    // places counted above stay where they were.
    if api == Api::Responses {
        let mut at = 0;
        out.retain(|item| {
            at += 1;
            let old = at <= cut && kind(item) == "reasoning";
            report.thoughts_dropped += usize::from(old);
            !old
        });
    }
    report.estimate = out.iter().map(estimate).sum();
    (out, report)
}

/// Add the note to a result's text, in whichever shape it is.
fn add_note(api: Api, holder: &mut Json, field: &str, text_added: &str) {
    let note = match holder.get(field) {
        Some(Json::String(text)) => Json::String(format!("{text}\n\n{text_added}")),
        Some(Json::Array(parts)) => {
            let kind = if api == Api::Responses { "input_text" } else { "text" };
            let mut parts = parts.clone();
            parts.push(Json::Object(vec![
                ("type".into(), Json::String(kind.into())),
                ("text".into(), Json::String(text_added.into())),
            ]));
            Json::Array(parts)
        }
        _ => return,
    };
    holder.set(field, note);
}

/// Tell the model when it has made the same call for the same result again and again. What is
/// added depends only on the history up to there, so it is the same on every later request.
fn note_loops(api: Api, messages: &mut [Json]) -> usize {
    fn written(value: Option<&Json>) -> String {
        let mut out = String::new();
        if let Some(value) = value {
            value.write(&mut out);
        }
        out
    }
    let mut calls: HashMap<String, String> = HashMap::new();
    let (mut last, mut times, mut noted) = (String::new(), 0, 0);
    // One result: whether it closes a run of the same call and result.
    let mut looping = |calls: &HashMap<String, String>, id: Option<&Json>, result: Option<&Json>| {
        let Some(call) = id.and_then(Json::as_str).and_then(|id| calls.get(id)) else {
            return false;
        };
        let now = format!("{call}\n{}", written(result));
        times = if now == last { times + 1 } else { 1 };
        last = now;
        times >= LOOP
    };
    let call = |calls: &mut HashMap<String, String>,
                id: Option<&Json>,
                name: Option<&Json>,
                args: Option<&Json>,
                turn: usize| {
        if let Some(id) = id.and_then(Json::as_str) {
            calls.insert(id.to_owned(), format!("{turn}\n{}\n{}", written(name), written(args)));
        }
    };
    // Which of the person's turns this is; runs do not carry over from one to the next.
    let mut turn = 0;
    for message in messages.iter_mut() {
        // A person speaking ends a run: asking for the same thing again is their choice.
        if api.spoken_by_person(message) {
            turn += 1;
            calls.clear();
        }
        match api {
            Api::Chat => {
                if let Some(Json::Array(made)) = message.get("tool_calls") {
                    for one in made {
                        let f = one.get("function");
                        call(
                            &mut calls,
                            one.get("id"),
                            f.and_then(|f| f.get("name")),
                            f.and_then(|f| f.get("arguments")),
                            turn,
                        );
                    }
                }
                if role(message) == "tool" && looping(&calls, message.get("tool_call_id"), message.get("content")) {
                    add_note(api, message, "content", LOOPING);
                    noted += 1;
                }
            }
            Api::Anthropic => {
                let Some(Json::Array(content)) = message.get("content") else {
                    continue;
                };
                let mut content = content.clone();
                for block in &mut content {
                    if kind(block) == "tool_use" {
                        call(&mut calls, block.get("id"), block.get("name"), block.get("input"), turn);
                    } else if kind(block) == "tool_result"
                        && looping(&calls, block.get("tool_use_id"), block.get("content"))
                    {
                        add_note(api, block, "content", LOOPING);
                        noted += 1;
                    }
                }
                message.set("content", Json::Array(content));
            }
            Api::Responses => {
                if kind(message) == "function_call" {
                    call(
                        &mut calls,
                        message.get("call_id"),
                        message.get("name"),
                        message.get("arguments"),
                        turn,
                    );
                } else if kind(message) == "function_call_output"
                    && looping(&calls, message.get("call_id"), message.get("output"))
                {
                    add_note(api, message, "output", LOOPING);
                    noted += 1;
                }
            }
        }
    }
    noted
}

/// Advise under one result; whether anything was added.
fn hint(api: Api, holder: &mut Json, field: &str) -> bool {
    let Some(line) = hints::for_result(&text_of(holder.get(field))) else {
        return false;
    };
    add_note(api, holder, field, &line);
    true
}

/// Add advice under known errors, in the whole history so that it reads the same every time.
/// Counts those in the results that came after the model last spoke, so each is counted once.
fn note_hints(api: Api, messages: &mut [Json]) -> usize {
    let mut new = 0;
    for message in messages.iter_mut() {
        if role(message) == "assistant" || kind(message) == "function_call" {
            new = 0;
        }
        match api {
            Api::Chat if role(message) == "tool" => new += usize::from(hint(api, message, "content")),
            Api::Responses if kind(message) == "function_call_output" => {
                new += usize::from(hint(api, message, "output"));
            }
            Api::Anthropic => {
                let Some(Json::Array(content)) = message.get("content") else {
                    continue;
                };
                let mut content = content.clone();
                for block in content.iter_mut().filter(|b| kind(b) == "tool_result") {
                    new += usize::from(hint(api, block, "content"));
                }
                message.set("content", Json::Array(content));
            }
            _ => {}
        }
    }
    new
}

/// Stop thinking from using up the whole reply: leave a quarter of it for the answer. A budget
/// the client set stands. The responses API has no field for one.
fn cap_thinking(api: Api, request: &mut Json, sglang: bool) {
    let number = |value: Option<&Json>| match value {
        Some(Json::Number(n)) => n.parse::<u64>().ok(),
        _ => None,
    };
    let most = number(request.get("max_tokens")).or_else(|| number(request.get("max_completion_tokens")));
    let Some(most) = most.filter(|&m| m >= MIN_CAPPED) else {
        return;
    };
    let budget = Json::Number((most / 4 * 3).to_string());
    match api {
        Api::Chat => {
            let given = [
                "thinking_token_budget",
                "thinking_budget",
                "thinking_budget_tokens",
                "reasoning_budget_tokens",
                "reasoning",
                "thinking",
            ];
            if given.iter().all(|k| request.get(k).is_none()) {
                request.set("thinking_token_budget", budget);
            }
        }
        Api::Anthropic => {
            if let Some(mut thinking) = request.get("thinking").cloned() {
                // SGLang refuses a budget beside adaptive thinking; Radiance takes it.
                let refused = sglang && kind(&thinking) == "adaptive";
                if kind(&thinking) != "disabled" && !refused && thinking.get("budget_tokens").is_none() {
                    thinking.set("budget_tokens", budget);
                    request.set("thinking", thinking);
                }
            }
        }
        Api::Responses => {}
    }
}

/// Where a request says how hard to think, and the word it gives.
fn effort_of(api: Api, request: &Json) -> Option<&Json> {
    match api {
        Api::Chat => request.get("reasoning_effort"),
        Api::Anthropic => request.get("output_config")?.get("effort"),
        Api::Responses => request.get("reasoning")?.get("effort"),
    }
}

fn set_effort(api: Api, request: &mut Json, effort: Json) {
    let outer = match api {
        Api::Chat => return request.set("reasoning_effort", effort),
        Api::Anthropic => "output_config",
        Api::Responses => "reasoning",
    };
    if let Some(mut inner) = request.get(outer).cloned() {
        inner.set("effort", effort);
        request.set(outer, inner);
    }
}

impl Rewriter {
    /// Edit a chat request in place.
    pub fn apply(&mut self, api: Api, request: &mut Json, options: &Options) -> Option<Report> {
        let Some(Json::Array(messages)) = request.get(api.history()) else {
            return None;
        };
        let key = key_of(api, messages);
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
        // Everything before this may be pruned. It only ever grows with a history, so a
        // cut past it means the history is not the one it was made for.
        let last_user = messages.iter().rposition(|m| api.spoken_by_person(m)).unwrap_or(0);
        let reach = last_user.max(messages.len().saturating_sub(RECENT));
        if conversation.cut > reach {
            conversation.cut = 0;
        }

        let mut noted = messages.to_vec();
        if api == Api::Anthropic {
            name_references(&mut noted);
        }
        let loops = note_loops(api, &mut noted);
        let hinted = if options.hints { note_hints(api, &mut noted) } else { 0 };
        let messages = &noted;
        let (mut out, mut report) = pruned(api, messages, conversation.cut);
        let limit = (options.context as f64 * options.threshold) as usize;
        let mut moved = false;
        if report.estimate > limit && reach > conversation.cut {
            let (next, next_report) = pruned(api, messages, reach);
            // Moving the cut costs a re-read, so it has to free enough room.
            let saved = report.estimate.saturating_sub(next_report.estimate);
            if saved >= (options.context as f64 * MIN_SAVING) as usize {
                conversation.cut = reach;
                (out, report) = (next, next_report);
                moved = true;
            }
        }

        if options.pin_effort {
            // Kept between requests, so only a short word is remembered.
            let effort = effort_of(api, request).filter(|e| e.as_str().is_some_and(|e| e.len() <= 16));
            if let Some(now) = effort.cloned() {
                match &conversation.effort {
                    // A re-read is being paid anyway, so take the new choice.
                    Some(first) if *first != now && !moved => {
                        set_effort(api, request, first.clone());
                        report.effort_pinned = true;
                    }
                    _ => conversation.effort = Some(now),
                }
            }
        }
        report.loops = loops;
        report.hints = hinted;
        request.set(api.history(), Json::Array(out));
        cap_thinking(api, request, self.sglang);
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
            hints: false,
        }
    }

    #[test]
    fn tool_references_become_text() {
        let body = r#"{"messages":[{"role":"user","content":[{"type":"tool_result","tool_use_id":"a",
            "content":[{"type":"tool_reference","tool_name":"WebSearch"}]}]}]}"#;
        let mut json = Json::parse(body).unwrap();
        Rewriter::default()
            .apply(Api::Anthropic, &mut json, &options(100_000))
            .unwrap();
        let mut out = String::new();
        json.write(&mut out);
        assert!(
            out.contains("Tool loaded: WebSearch") && !out.contains("tool_reference"),
            "{out}"
        );
    }

    #[test]
    fn hints_go_under_known_errors_and_are_counted_once() {
        let body = r#"{"messages":[{"role":"user","content":"go"},
            {"role":"assistant","content":""},{"role":"tool","content":"zsh: command not found: timeout"},
            {"role":"assistant","content":""},{"role":"tool","content":"fatal: not a git repository"}]}"#;
        let mut on = options(100_000);
        on.hints = true;
        let mut json = Json::parse(body).unwrap();
        let report = Rewriter::default().apply(Api::Chat, &mut json, &on).unwrap();
        let mut out = String::new();
        json.write(&mut out);
        assert_eq!((report.hints, out.matches("[sarissio:").count()), (1, 2));
        let mut json = Json::parse(body).unwrap();
        Rewriter::default()
            .apply(Api::Chat, &mut json, &options(100_000))
            .unwrap();
        assert_eq!(json, Json::parse(body).unwrap(), "off unless asked for");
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
        let report = Rewriter::default()
            .apply(Api::Chat, &mut body, &options(1_000_000))
            .unwrap();
        assert_eq!((report.cut, body), (0, before));
    }

    #[test]
    fn prunes_once_and_then_stays_put() {
        let mut rewriter = Rewriter::default();
        let mut body = request("high", 3);
        let first = rewriter.apply(Api::Chat, &mut body, &options(1500)).unwrap();
        // Cut at the third user message: two thoughts, one repeated output.
        assert_eq!((first.cut, first.thoughts_dropped, first.repeats_dropped), (7, 2, 1));
        let mut later = request("high", 4);
        let second = rewriter.apply(Api::Chat, &mut later, &options(1_000_000)).unwrap();
        assert_eq!(second.cut, 7);
        let (Some(Json::Array(a)), Some(Json::Array(b))) = (body.get("messages"), later.get("messages")) else {
            panic!("no messages");
        };
        assert_eq!(a[..7], b[..7], "the pruned prefix must not change");
    }

    #[test]
    fn a_long_task_is_pruned_behind_its_latest_steps() {
        let big = "x".repeat(1000);
        let mut messages = vec![r#"{"role":"user","content":"do it all"}"#.to_owned()];
        for _ in 0..30 {
            messages.push(r#"{"role":"assistant","content":"","reasoning_content":"hmm"}"#.into());
            messages.push(format!(r#"{{"role":"tool","content":"{big}"}}"#));
        }
        let mut body = Json::parse(&format!(r#"{{"messages":[{}]}}"#, messages.join(","))).unwrap();
        let report = Rewriter::default().apply(Api::Chat, &mut body, &options(1500)).unwrap();
        assert_eq!((report.cut, report.thoughts_dropped), (41, 20));
    }

    #[test]
    fn little_to_save_leaves_the_prefix_alone() {
        let mut rewriter = Rewriter::default();
        let first = rewriter
            .apply(Api::Chat, &mut request("high", 3), &options(1500))
            .unwrap();
        // Still over the limit, but one more turn frees under a tenth of it.
        let next = rewriter
            .apply(Api::Chat, &mut request("high", 4), &options(5000))
            .map(|r| (r.cut, r.estimate > 2500));
        assert_eq!(next, Some((first.cut, false)));
        let mut tight = options(5000);
        tight.threshold = 0.1;
        let held = rewriter.apply(Api::Chat, &mut request("high", 4), &tight).unwrap();
        assert_eq!(held.cut, first.cut);
    }

    #[test]
    fn a_cut_from_a_longer_history_is_forgotten() {
        let mut rewriter = Rewriter::default();
        rewriter.apply(Api::Chat, &mut request("high", 3), &options(1500));
        let report = rewriter
            .apply(Api::Chat, &mut request("high", 2), &options(1_000_000))
            .unwrap();
        assert_eq!(report.cut, 0);
    }

    #[test]
    fn a_new_conversation_starts_fresh() {
        let mut rewriter = Rewriter::default();
        rewriter.apply(Api::Chat, &mut request("xhigh", 2), &options(1_000_000));
        let text = r#"{"reasoning_effort":"low","messages":[{"role":"system","content":"s"},{"role":"user","content":"question 0"}]}"#;
        let mut body = Json::parse(text).unwrap();
        let report = rewriter.apply(Api::Chat, &mut body, &options(1_000_000)).unwrap();
        assert!(!report.effort_pinned);
        assert_eq!(body.get("reasoning_effort").unwrap().as_str(), Some("low"));
    }

    #[test]
    fn other_chats_leave_a_long_one_alone() {
        let mut rewriter = Rewriter::default();
        let mut long = request("high", 3);
        rewriter.apply(Api::Chat, &mut long, &options(1500));
        for first in ["another question", "Write a title for this chat"] {
            let text = format!(
                r#"{{"reasoning_effort":"low","messages":[{{"role":"system","content":"t"}},{{"role":"user","content":"{first}"}}]}}"#
            );
            rewriter.apply(Api::Chat, &mut Json::parse(&text).unwrap(), &options(1500));
        }
        let mut again = request("high", 3);
        rewriter.apply(Api::Chat, &mut again, &options(1500));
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
        rewriter.apply(Api::Chat, &mut long, &options(1500));
        rewriter.apply(Api::Chat, &mut chat("two", 1), &options(1500));
        let mut again = chat("one", 3);
        let report = rewriter.apply(Api::Chat, &mut again, &options(1500)).unwrap();
        assert_eq!((report.cut, again), (7, long));
    }

    #[test]
    fn old_conversations_are_dropped() {
        let mut rewriter = Rewriter::default();
        for i in 0..MAX_CONVERSATIONS * 2 {
            rewriter.apply(Api::Chat, &mut chat(&i.to_string(), 1), &options(1_000_000));
        }
        assert_eq!(rewriter.conversations.len(), MAX_CONVERSATIONS);
    }

    #[test]
    fn effort_is_never_added() {
        let mut rewriter = Rewriter::default();
        rewriter.apply(Api::Chat, &mut request("xhigh", 1), &options(1_000_000));
        let mut body = request("high", 2);
        body.remove("reasoning_effort");
        rewriter.apply(Api::Chat, &mut body, &options(1_000_000));
        assert_eq!(body.get("reasoning_effort"), None);
    }

    #[test]
    fn effort_stays_what_it_first_was() {
        let mut rewriter = Rewriter::default();
        rewriter.apply(Api::Chat, &mut request("xhigh", 1), &options(1_000_000));
        let mut body = request("high", 2);
        let report = rewriter.apply(Api::Chat, &mut body, &options(1_000_000)).unwrap();
        assert!(report.effort_pinned);
        assert_eq!(body.get("reasoning_effort").unwrap().as_str(), Some("xhigh"));
    }

    fn parsed(text: &str) -> Json {
        Json::parse(text).unwrap()
    }

    /// Two turns of Claude Code, the second with the same file read twice.
    fn anthropic(effort: &str, mark: bool) -> Json {
        let big = "x".repeat(1000);
        let mark = if mark {
            r#","cache_control":{"type":"ephemeral"}"#
        } else {
            ""
        };
        let result =
            format!(r#"{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t","content":"{big}"}}]}}"#);
        let call = r#"{"role":"assistant","content":[{"type":"thinking","thinking":"hmm"},{"type":"tool_use","id":"t","name":"Read","input":{}}]}"#;
        parsed(&format!(
            r#"{{"output_config":{{"effort":"{effort}"}},"messages":[{{"role":"user","content":[{{"type":"text","text":"go"{mark}}}]}},{call},{result},{call},{result},{{"role":"user","content":"again"}},{call},{result}]}}"#
        ))
    }

    #[test]
    fn claude_code_is_pruned_and_pinned_too() {
        let mut rewriter = Rewriter::default();
        rewriter.apply(Api::Anthropic, &mut anthropic("high", true), &options(1_000_000));
        // The mark has moved and the effort changed; it is still the same chat.
        let mut body = anthropic("low", false);
        let report = rewriter.apply(Api::Anthropic, &mut body, &options(1_000_000)).unwrap();
        assert!(report.effort_pinned);
        assert_eq!(effort_of(Api::Anthropic, &body).and_then(Json::as_str), Some("high"));
        let report = rewriter.apply(Api::Anthropic, &mut body, &options(1000)).unwrap();
        // A tool's result is not the person speaking, so the cut is at "again".
        assert_eq!((report.cut, report.thoughts_dropped, report.repeats_dropped), (5, 2, 1));
        let mut out = String::new();
        body.write(&mut out);
        assert_eq!(out.matches("hmm").count(), 1);
        assert_eq!(out.matches(REPEATED).count(), 1);
    }

    #[test]
    fn codex_is_pruned_and_pinned_too() {
        let big = "x".repeat(1000);
        let turn = format!(
            r#"{{"type":"reasoning","content":[{{"type":"reasoning_text","text":"hmm"}}]}},{{"type":"function_call","call_id":"c","name":"sh","arguments":"{{}}"}},{{"type":"function_call_output","call_id":"c","output":"{big}"}}"#
        );
        let body = |effort: &str| {
            parsed(&format!(
                r#"{{"reasoning":{{"effort":"{effort}"}},"input":[{{"role":"user","content":"go"}},{turn},{turn},{{"role":"user","content":"again"}},{turn}]}}"#
            ))
        };
        let mut rewriter = Rewriter::default();
        rewriter.apply(Api::Responses, &mut body("high"), &options(1_000_000));
        let mut next = body("low");
        let report = rewriter.apply(Api::Responses, &mut next, &options(1000)).unwrap();
        assert_eq!((report.cut, report.thoughts_dropped, report.repeats_dropped), (7, 2, 1));
        // The pruning moved the cut, so the new effort is taken.
        assert!(!report.effort_pinned);
        let again = rewriter
            .apply(Api::Responses, &mut body("high"), &options(1000))
            .unwrap();
        assert!(again.effort_pinned);
    }

    #[test]
    fn only_chats_have_a_shape() {
        assert_eq!(Api::of("/v1/messages?beta=true"), Some(Api::Anthropic));
        assert_eq!(Api::of("/v1/messages/count_tokens"), None);
        assert_eq!(Api::of("/v1/chat/completions"), Some(Api::Chat));
        assert_eq!(Api::of("/v1/chat/completions/input_tokens"), None);
    }

    #[test]
    fn a_loop_is_told_from_the_third_time() {
        let turn = |i: usize, out: &str| {
            format!(
                r#"{{"role":"assistant","content":"","tool_calls":[{{"id":"c{i}","function":{{"name":"sh","arguments":"ls"}}}}]}},{{"role":"tool","tool_call_id":"c{i}","content":"{out}"}}"#
            )
        };
        let chat = |outs: &[&str]| {
            let turns: Vec<String> = outs.iter().enumerate().map(|(i, o)| turn(i, o)).collect();
            parsed(&format!(
                r#"{{"messages":[{{"role":"user","content":"go"}},{}]}}"#,
                turns.join(",")
            ))
        };
        let run = |mut body: Json| {
            let report = Rewriter::default()
                .apply(Api::Chat, &mut body, &options(1_000_000))
                .unwrap();
            let mut out = String::new();
            body.write(&mut out);
            (report.loops, out.matches("[sarissio:").count())
        };
        assert_eq!(run(chat(&["a", "a"])), (0, 0));
        assert_eq!(run(chat(&["a", "a", "a", "a"])), (2, 2));
        // A result that changes is progress.
        assert_eq!(run(chat(&["a", "a", "b", "a"])), (0, 0));
        // The other two shapes.
        let mut body = anthropic("low", false);
        assert_eq!(
            Rewriter::default()
                .apply(Api::Anthropic, &mut body, &options(1_000_000))
                .unwrap()
                .loops,
            0
        );
        let pair = r#"{"type":"function_call","call_id":"c","name":"sh","arguments":"{}"},{"type":"function_call_output","call_id":"c","output":"x"}"#;
        let mut body = parsed(&format!(
            r#"{{"input":[{{"role":"user","content":"go"}},{pair},{pair},{pair}]}}"#
        ));
        assert_eq!(
            Rewriter::default()
                .apply(Api::Responses, &mut body, &options(1_000_000))
                .unwrap()
                .loops,
            1
        );
    }

    #[test]
    fn thinking_leaves_room_for_the_answer() {
        let budget = |api, text: &str| {
            let mut body = parsed(text);
            cap_thinking(api, &mut body, false);
            let mut out = String::new();
            body.write(&mut out);
            out
        };
        assert!(budget(Api::Chat, r#"{"max_tokens":8000}"#).contains(r#""thinking_token_budget":6000"#));
        assert!(!budget(Api::Chat, r#"{"max_tokens":16}"#).contains("budget"));
        assert!(!budget(Api::Chat, r#"{"max_tokens":8000,"thinking_budget":10}"#).contains("token_budget"));
        let adaptive = r#"{"max_tokens":8000,"thinking":{"type":"adaptive"}}"#;
        assert!(budget(Api::Anthropic, adaptive).contains(r#""budget_tokens":6000"#));
        assert!(!budget(Api::Anthropic, r#"{"max_tokens":8000}"#).contains("budget"));
    }

    #[test]
    fn sglang_gets_no_budget_beside_adaptive_thinking() {
        let with = |thinking: &str| {
            let text = format!(r#"{{"max_tokens":8000,"thinking":{{"type":"{thinking}"}}}}"#);
            let mut request = Json::parse(&text).unwrap();
            cap_thinking(Api::Anthropic, &mut request, true);
            request.get("thinking").unwrap().get("budget_tokens").is_some()
        };
        assert!(!with("adaptive"));
        assert!(with("enabled"));
    }
}
