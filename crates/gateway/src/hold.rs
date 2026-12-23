//! With `--hold`, a reply's tool calls are kept back until they have been judged. Text
//! streams through as before; if a call is found risky the agent gets a note in its place.

use crate::watch;
use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj, out, s};

/// More than this kept back is not judged, so it is not let through either.
const MOST: usize = 8 << 20;
const TOO_LARGE: &str = "Sarissio held a reply too large to check.";

/// Says why the calls in a body may not go to the agent, or nothing if they may.
pub type Gate<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Takes a reply apart as it arrives and gives back what the agent may have so far. The
/// reply is sent without chunking or a length, ended by closing the connection.
pub struct Holder<'a> {
    gate: Gate<'a>,
    head: Vec<u8>,
    started: bool,
    chunked: bool,
    stream: bool,
    raw: Vec<u8>,
    /// Body not yet passed on: part of an event, or everything from the first call.
    body: Vec<u8>,
    held: Option<usize>,
}

impl<'a> Holder<'a> {
    pub fn new(gate: Gate<'a>) -> Holder<'a> {
        Holder {
            gate,
            head: Vec::new(),
            started: false,
            chunked: false,
            stream: false,
            raw: Vec::new(),
            body: Vec::new(),
            held: None,
        }
    }

    pub fn feed(&mut self, data: &[u8]) -> Vec<u8> {
        let mut send = Vec::new();
        if self.started {
            self.raw.extend_from_slice(data);
        } else {
            self.head.extend_from_slice(data);
            let Some(end) = self.head.windows(4).position(|w| w == b"\r\n\r\n") else {
                return send;
            };
            self.raw = self.head.split_off(end + 4);
            let head = String::from_utf8_lossy(&self.head[..end]).into_owned();
            for line in head.split("\r\n") {
                let lower = line.to_ascii_lowercase();
                self.chunked |= lower.starts_with("transfer-encoding:") && lower.contains("chunked");
                self.stream |= lower.starts_with("content-type:") && lower.contains("text/event-stream");
                if !["transfer-encoding:", "content-length:", "connection:"]
                    .iter()
                    .any(|h| lower.starts_with(h))
                {
                    send.extend_from_slice(line.as_bytes());
                    send.extend_from_slice(b"\r\n");
                }
            }
            send.extend_from_slice(b"Connection: close\r\n\r\n");
            self.started = true;
        }
        self.unchunk();
        if self.stream && self.held.is_none() {
            let mut passed = 0;
            while let Some(end) = event_end(&self.body[passed..]) {
                let event = &self.body[passed..passed + end];
                if is_call(&String::from_utf8_lossy(event)) {
                    self.held = Some(0);
                    break;
                }
                passed += end;
            }
            send.extend(self.body.drain(..passed));
        }
        // A comment line now and then, so a long wait is not taken for a dead connection.
        if let Some(size) = self.held {
            if self.body.len() >= size + 4096 {
                self.held = Some(self.body.len());
                send.extend_from_slice(b": holding\n\n");
            }
        }
        send
    }

    /// The rest, once the reply is complete: as it came, or the note in place of the calls.
    pub fn finish(mut self) -> Vec<u8> {
        if !self.started {
            return self.head;
        }
        let rest = std::mem::take(&mut self.body);
        if rest.len() > MOST {
            return TOO_LARGE.as_bytes().to_vec();
        }
        let text = String::from_utf8_lossy(&rest);
        let why = (self.held.is_some() || !self.stream)
            .then(|| (self.gate)(&text))
            .flatten();
        match why {
            None => rest,
            Some(why) if self.stream => replaced_events(&text, &why).into_bytes(),
            Some(why) => replaced_whole(&text, &why).map_or(rest, String::into_bytes),
        }
    }

    pub fn too_large(&self) -> bool {
        self.body.len() > MOST
    }

    fn unchunk(&mut self) {
        if !self.chunked {
            self.body.append(&mut self.raw);
            return;
        }
        while let Some(line) = self.raw.windows(2).position(|w| w == b"\r\n") {
            let size = std::str::from_utf8(&self.raw[..line])
                .ok()
                .and_then(|l| usize::from_str_radix(l.split(';').next()?.trim(), 16).ok());
            let Some(size) = size.filter(|&size| size > 0 && size <= MOST) else {
                return;
            };
            let start = line + 2;
            if self.raw.len() < start + size + 2 {
                return;
            }
            self.body.extend_from_slice(&self.raw[start..start + size]);
            self.raw.drain(..start + size + 2);
        }
    }
}

fn event_end(body: &[u8]) -> Option<usize> {
    body.windows(2).position(|w| w == b"\n\n").map(|at| at + 2)
}

fn data(event: &str) -> Option<Json> {
    event
        .lines()
        .find_map(|l| l.strip_prefix("data:"))
        .and_then(|d| Json::parse(d.trim()))
}

fn kind(value: Option<&Json>) -> &str {
    value
        .and_then(|v| v.get("type"))
        .and_then(Json::as_str)
        .unwrap_or_default()
}

/// Whether an event is the start or a piece of a tool call, in any of the three APIs.
fn is_call(event: &str) -> bool {
    let json = data(event);
    let json = json.as_ref();
    !watch::calls_in(event).is_empty()
        || kind(json.and_then(|j| j.get("item"))) == "function_call"
        || kind(json).starts_with("response.function_call")
}

fn event(name: Option<&str>, json: &Json) -> String {
    let name = name.map_or(String::new(), |name| format!("event: {name}\n"));
    format!("{name}data: {}\n\n", out(json))
}

fn message(why: &str) -> Json {
    obj([
        ("type", s("message")),
        ("id", s("msg_sarissio_held")),
        ("status", s("completed")),
        ("role", s("assistant")),
        (
            "content",
            Json::Array(vec![obj([
                ("type", s("output_text")),
                ("text", s(why)),
                ("annotations", Json::Array(Vec::new())),
            ])]),
        ),
    ])
}

/// Events that end the answer with the note, in the shape the held ones had.
fn replaced_events(held: &str, why: &str) -> String {
    let events: Vec<Json> = held.split("\n\n").filter_map(data).collect();
    let Some(first) = events.first() else {
        return String::new();
    };
    let mut result = String::new();
    if first.get("choices").is_some() {
        let chunk = |delta: Json, finish: Json| {
            let mut chunk = first.clone();
            chunk.remove("usage");
            chunk.set(
                "choices",
                Json::Array(vec![obj([
                    ("index", n(0)),
                    ("delta", delta),
                    ("finish_reason", finish),
                ])]),
            );
            event(None, &chunk)
        };
        result += &chunk(obj([("content", s(why))]), Json::Null);
        result += &chunk(obj([]), s("stop"));
        for usage in events
            .iter()
            .filter(|e| matches!(e.get("choices"), Some(Json::Array(c)) if c.is_empty()))
        {
            result += &event(None, usage);
        }
        result += "data: [DONE]\n\n";
    } else if kind(Some(first)).starts_with("content_block") {
        let index = first.get("index").cloned().unwrap_or(n(0));
        let named = |name: &str, fields: Vec<(String, Json)>| {
            let mut all = vec![("type".to_owned(), s(name))];
            all.extend(fields);
            event(Some(name), &Json::Object(all))
        };
        let at = |key: &str, value: Json| vec![("index".to_owned(), index.clone()), (key.to_owned(), value)];
        result += &named(
            "content_block_start",
            at("content_block", obj([("type", s("text")), ("text", s(""))])),
        );
        result += &named(
            "content_block_delta",
            at("delta", obj([("type", s("text_delta")), ("text", s(why))])),
        );
        result += &named("content_block_stop", vec![("index".to_owned(), index.clone())]);
        let mut fields = vec![(
            "delta".to_owned(),
            obj([("stop_reason", s("end_turn")), ("stop_sequence", Json::Null)]),
        )];
        let usage = events
            .iter()
            .find(|e| kind(Some(e)) == "message_delta")
            .and_then(|e| e.get("usage"));
        fields.extend(usage.map(|u| ("usage".to_owned(), u.clone())));
        result += &named("message_delta", fields);
        result += &named("message_stop", Vec::new());
    } else {
        let item = message(why);
        let index = first.get("output_index").cloned().unwrap_or(n(0));
        let part = |name: &str| {
            event(
                Some(name),
                &obj([
                    ("type", s(name)),
                    ("output_index", index.clone()),
                    ("item", item.clone()),
                ]),
            )
        };
        result += &part("response.output_item.added");
        result += &event(
            Some("response.output_text.delta"),
            &obj([
                ("type", s("response.output_text.delta")),
                ("output_index", index.clone()),
                ("content_index", n(0)),
                ("item_id", s("msg_sarissio_held")),
                ("delta", s(why)),
            ]),
        );
        result += &part("response.output_item.done");
        if let Some(mut done) = events.into_iter().find(|e| kind(Some(e)) == "response.completed") {
            if let Some(mut response) = done.get("response").cloned() {
                response.set(
                    "output",
                    Json::Array(without(response.get("output"), "function_call", item)),
                );
                done.set("response", response);
            }
            result += &event(Some("response.completed"), &done);
        }
    }
    result
}

/// A list with the calls taken out and the note put at its end.
fn without(list: Option<&Json>, call: &str, note: Json) -> Vec<Json> {
    let mut kept: Vec<Json> = match list {
        Some(Json::Array(items)) => items.iter().filter(|i| kind(Some(i)) != call).cloned().collect(),
        _ => Vec::new(),
    };
    kept.push(note);
    kept
}

/// The same for an answer that came whole.
fn replaced_whole(body: &str, why: &str) -> Option<String> {
    let mut json = Json::parse(body.trim())?;
    if let Some(Json::Array(choices)) = json.get("choices") {
        let mut choices = choices.clone();
        for choice in &mut choices {
            let mut said = choice.get("message")?.clone();
            said.remove("tool_calls");
            said.set("content", s(why));
            choice.set("message", said);
            choice.set("finish_reason", s("stop"));
        }
        json.set("choices", Json::Array(choices));
    } else if json.get("content").is_some() {
        let note = obj([("type", s("text")), ("text", s(why))]);
        json.set("content", Json::Array(without(json.get("content"), "tool_use", note)));
        json.set("stop_reason", s("end_turn"));
    } else {
        json.set(
            "output",
            Json::Array(without(json.get("output"), "function_call", message(why))),
        );
    }
    Some(out(&json))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";

    fn run(reply: &[u8], gate: Gate, step: usize) -> String {
        let mut holder = Holder::new(gate);
        let mut sent: Vec<u8> = reply.chunks(step).flat_map(|c| holder.feed(c)).collect();
        sent.extend(holder.finish());
        let sent = String::from_utf8(sent).unwrap();
        sent.split_once("\r\n\r\n").unwrap().1.to_owned()
    }

    fn chunked(events: &[&str]) -> Vec<u8> {
        let mut reply = HEAD.to_owned();
        for e in events {
            let e = format!("data: {e}\n\n");
            reply += &format!("{:x}\r\n{e}\r\n", e.len());
        }
        (reply + "0\r\n\r\n").into_bytes()
    }

    #[test]
    fn a_passed_reply_is_unchanged_and_a_held_one_loses_its_calls() {
        let streams: [&[&str]; 3] = [
            &[
                r#"{"id":"a","choices":[{"index":0,"delta":{"content":"Sure."}}]}"#,
                r#"{"id":"a","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"name":"bash","arguments":"{\"command\":\"rm -r x\"}"}}]}}]}"#,
                r#"{"id":"a","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
            ],
            &[
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Sure."}}"#,
                r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","name":"Bash","input":{}}}"#,
                r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"command\":\"rm -r x\"}"}}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"}}"#,
            ],
            &[
                r#"{"type":"response.output_text.delta","delta":"Sure."}"#,
                r#"{"type":"response.output_item.added","output_index":1,"item":{"type":"function_call","name":"shell","arguments":""}}"#,
                r#"{"type":"response.output_item.done","output_index":1,"item":{"type":"function_call","name":"shell","arguments":"{\"command\":\"rm -r x\"}"}}"#,
                r#"{"type":"response.completed","response":{"output":[{"type":"function_call","name":"shell"}]}}"#,
            ],
        ];
        for events in streams {
            let reply = chunked(events);
            let whole: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
            for step in [7, 4096] {
                assert_eq!(run(&reply, &|_| None, step), whole);
                let held = run(
                    &reply,
                    &|body| {
                        assert_eq!(watch::calls_in(body)[0].shown(), "rm -r x");
                        Some("HELD".into())
                    },
                    step,
                );
                assert!(
                    held.contains("Sure.") && held.contains("HELD") && !held.contains("rm -r"),
                    "{held}"
                );
            }
        }
    }

    #[test]
    fn a_whole_answer_is_held_the_same_way() {
        for body in [
            r#"{"choices":[{"message":{"tool_calls":[{"function":{"name":"bash","arguments":"{\"command\":\"rm -r x\"}"}}]},"finish_reason":"tool_calls"}]}"#,
            r#"{"content":[{"type":"tool_use","name":"Bash","input":{"command":"rm -r x"}}],"stop_reason":"tool_use"}"#,
            r#"{"output":[{"type":"function_call","name":"shell","arguments":"{\"command\":\"rm -r x\"}"}]}"#,
        ] {
            let reply = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            let held = run(reply.as_bytes(), &|_| Some("HELD".into()), 16);
            assert!(held.contains("HELD") && !held.contains("rm -r"), "{held}");
            assert_eq!(run(reply.as_bytes(), &|_| None, 16), body);
        }
    }
}
