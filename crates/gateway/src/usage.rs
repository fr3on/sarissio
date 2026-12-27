//! What an answer says it cost, read as it passes by. Only counts are kept.

use sarissio_common::json::Json;

/// A line longer than this is let go: it is not one that carries the counts.
const LONGEST: usize = 4 << 20;

#[derive(Default)]
pub struct Usage {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cached: Option<u64>,
    pub reasoning: Option<u64>,
    pub finish: String,
    /// It came as events, so the first byte was the first token.
    pub streamed: bool,
    line: Vec<u8>,
}

impl Usage {
    /// Take in the next bytes of the reply, headers and all.
    pub fn feed(&mut self, data: &[u8]) {
        for part in data.split_inclusive(|&b| b == b'\n') {
            if self.line.len() + part.len() > LONGEST {
                self.line.clear();
            }
            self.line.extend_from_slice(part);
            if part.ends_with(b"\n") {
                self.read();
                self.line.clear();
            }
        }
    }

    /// The reply has ended: a whole answer has no newline after it.
    pub fn end(&mut self) {
        self.read();
        self.line.clear();
    }

    /// Everything the request held, what was reused included.
    pub fn context(&self) -> Option<u64> {
        self.input
    }

    fn read(&mut self) {
        let Ok(line) = std::str::from_utf8(&self.line) else {
            return;
        };
        let line = line.trim();
        let (text, event) = match line.strip_prefix("data:") {
            Some(rest) => (rest.trim(), true),
            None => (line, false),
        };
        if !text.starts_with('{') || !(text.contains("\"usage\"") || text.contains("_reason\"")) {
            return;
        }
        let Some(json) = Json::parse(text) else {
            return;
        };
        self.streamed |= event;
        let inner = json.get("message").or_else(|| json.get("response"));
        for holder in [Some(&json), inner].into_iter().flatten() {
            if let Some(usage @ Json::Object(_)) = holder.get("usage") {
                self.count(usage);
            }
        }
        let choice = match json.get("choices") {
            Some(Json::Array(choices)) => choices.first().and_then(|c| c.get("finish_reason")),
            _ => None,
        };
        let finish = choice
            .or_else(|| json.get("delta").and_then(|d| d.get("stop_reason")))
            .or_else(|| json.get("stop_reason"))
            .or_else(|| inner.and_then(|r| r.get("status")))
            .and_then(Json::as_str);
        if let Some(finish) = finish.filter(|f| *f != "in_progress") {
            self.finish = finish.to_owned();
        }
    }

    fn count(&mut self, usage: &Json) {
        let number = |json: Option<&Json>| match json {
            Some(Json::Number(n)) => n.parse::<u64>().ok(),
            _ => None,
        };
        let get = |name| number(usage.get(name));
        let within = |of, name| number(usage.get(of).and_then(|d: &Json| d.get(name)));
        // The Messages API counts what was reused apart from the rest.
        let apart = get("cache_read_input_tokens");
        if let Some(input) = get("input_tokens").or_else(|| get("prompt_tokens")) {
            self.input = Some(input + apart.unwrap_or(0));
        }
        // The count at the start of a stream is zero; the end has the real one.
        if let Some(output) = get("output_tokens").or_else(|| get("completion_tokens")) {
            self.output = Some(output.max(self.output.unwrap_or(0)));
        }
        let cached = apart
            .or_else(|| within("input_tokens_details", "cached_tokens"))
            .or_else(|| within("prompt_tokens_details", "cached_tokens"));
        self.cached = cached.or(self.cached);
        let reasoning = get("reasoning_tokens").or_else(|| within("output_tokens_details", "reasoning_tokens"));
        self.reasoning = reasoning.or(self.reasoning);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(parts: &[&str]) -> Usage {
        let mut usage = Usage::default();
        for part in parts {
            usage.feed(part.as_bytes());
        }
        usage.end();
        usage
    }

    #[test]
    fn a_stream_of_messages_is_counted_from_both_ends_however_it_is_cut() {
        let usage = read(&[
            "HTTP/1.1 200 OK\r\n\r\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_to",
            "kens\":11,\"cache_read_input_tokens\":100,\"output_tokens\":0}}}\n\n",
            "data: {\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":30}}\n\n",
        ]);
        assert_eq!(
            (usage.context(), usage.output, usage.cached),
            (Some(111), Some(30), Some(100))
        );
        assert_eq!(usage.finish, "end_turn");
        assert!(usage.streamed);
    }

    #[test]
    fn a_whole_chat_answer_is_counted() {
        let usage = read(&["HTTP/1.1 200 OK\r\n\r\n{\"choices\":[{\"finish_reason\":\"length\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":7,\"prompt_tokens_details\":{\"cached_tokens\":2},\"reasoning_tokens\":3}}"]);
        assert_eq!(
            (usage.input, usage.output, usage.cached, usage.reasoning),
            (Some(5), Some(7), Some(2), Some(3))
        );
        assert_eq!(usage.finish, "length");
        assert!(!usage.streamed);
    }
}
