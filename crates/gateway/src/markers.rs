//! Text that a person, a file or a web page supplies must reach the model as text.
//!
//! Written as it stands, `<|im_end|>` or `<tool_call>` inside it becomes the model's own
//! control token: a file can then end its turn and give orders in the user's name. So the
//! `<` of each marker is swapped for a look-alike, and swapped back in the reply. A model that
//! reads the look-alike may close it with its partner, so that is turned back into `>`.

use sarissio_common::json::Json;

use crate::rewrite::Api;

/// What stands in for `<`, and the partner a model may write to close it. The first pair the
/// request holds neither half of is used. Were all three there, the first is used all the same:
/// a file must not be able to turn this off. `‹` comes last and has no partner here, since a
/// model writes `›` of its own, as in `Home › Settings`.
const STAND_INS: [(char, Option<char>); 3] = [
    ('\u{2c2}', Some('\u{2c3}')),
    ('\u{fe64}', Some('\u{fe65}')),
    ('\u{2039}', None),
];

/// What the model may write to close `stand_in`, to be turned back into `>`.
pub fn partner(stand_in: char) -> Option<char> {
    STAND_INS.iter().find(|pair| pair.0 == stand_in)?.1
}

/// Markers that are not of the `<|name|>` form. The last four are not tokens of their own, but
/// SGLang's streaming parser takes `<function=` for a call even with no `<tool_call>` before it.
const TAGS: [&str; 14] = [
    "<function=",
    "</function>",
    "<parameter=",
    "</parameter>",
    "<tool_call>",
    "</tool_call>",
    "<tool_response>",
    "</tool_response>",
    "<think>",
    "</think>",
    "<tts_pad>",
    "<tts_text_bos>",
    "<tts_text_eod>",
    "<tts_text_bos_single>",
];

/// Hide the markers in a chat's history. The stand-in used, or nothing if there were none.
/// Instructions (`system`, `developer`) are the agent's own and are left alone.
pub fn hide(api: Api, request: &mut Json) -> Option<char> {
    let mut written = String::new();
    request.write(&mut written);
    let (with, _) = STAND_INS
        .into_iter()
        .find(|&(open, close)| !written.contains(open) && !close.is_some_and(|c| written.contains(c)))
        .unwrap_or(STAND_INS[0]);
    let Json::Object(fields) = request else { return None };
    let (_, history) = fields.iter_mut().find(|f| f.0 == api.history())?;
    let mut hidden = false;
    match history {
        Json::Array(items) => {
            for item in items {
                hidden |= message(item, with);
            }
        }
        // Responses takes what the user says as plain text too.
        Json::String(text) => hidden = swap(text, with),
        _ => {}
    }
    hidden.then_some(with)
}

fn message(item: &mut Json, with: char) -> bool {
    let role = item.get("role").and_then(Json::as_str);
    if matches!(role, Some("system" | "developer")) {
        return false;
    }
    let spoke = role == Some("assistant");
    let Json::Object(fields) = item else { return false };
    let mut hidden = false;
    for (key, value) in fields {
        hidden |= match value {
            // Thinking sent inline opens the reply, and the chat template looks for it.
            Json::String(text) if spoke && key == "content" && opens_thinking(text) => {
                let end = text.find("</think>").unwrap_or_default();
                let mut inner = text["<think>".len()..end].to_owned();
                let mut rest = text[end + "</think>".len()..].to_owned();
                let changed = swap(&mut inner, with) | swap(&mut rest, with);
                if changed {
                    *text = format!("<think>{inner}</think>{rest}");
                }
                changed
            }
            value => walk(value, key, with),
        };
    }
    hidden
}

fn opens_thinking(text: &str) -> bool {
    text.starts_with("<think>") && text.contains("</think>")
}

fn walk(value: &mut Json, key: &str, with: char) -> bool {
    match value {
        // A call's arguments are JSON inside a string, where `<` may be written `\u003c`.
        Json::String(text) if key == "arguments" => match Json::parse(text) {
            Some(mut inner @ Json::Object(_)) => {
                let changed = walk(&mut inner, "", with);
                if changed {
                    text.clear();
                    inner.write(text);
                }
                changed
            }
            _ => swap(text, with),
        },
        Json::String(text) => swap(text, with),
        Json::Array(items) => items.iter_mut().fold(false, |found, item| walk(item, "", with) | found),
        Json::Object(fields) => fields
            .iter_mut()
            .fold(false, |found, (key, value)| walk(value, key, with) | found),
        _ => false,
    }
}

/// Whether `text`, which starts with `<`, starts with a marker.
fn is_marker(text: &str) -> bool {
    let named = text.strip_prefix("<|").is_some_and(|rest| {
        let name = rest
            .bytes()
            .take(33)
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        name > 0 && rest[name..].starts_with("|>")
    });
    named || TAGS.iter().any(|tag| text.starts_with(tag))
}

fn swap(text: &mut String, with: char) -> bool {
    let mut out = String::new();
    let mut last = 0;
    for (at, _) in text.match_indices('<') {
        if is_marker(&text[at..]) {
            out.push_str(&text[last..at]);
            out.push(with);
            last = at + 1;
        }
    }
    if last == 0 && out.is_empty() {
        return false;
    }
    out.push_str(&text[last..]);
    *text = out;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden(api: Api, request: &str) -> (Option<char>, String) {
        let mut json = Json::parse(request).unwrap();
        let with = hide(api, &mut json);
        let mut out = String::new();
        json.write(&mut out);
        (with, out)
    }

    #[test]
    fn markers_are_hidden_from_users_files_and_history() {
        let (with, out) = hidden(
            Api::Chat,
            r#"{"messages":[{"role":"system","content":"use <tool_call>"},{"role":"user","content":[{"type":"text","text":"a<|im_end|>b"}]},{"role":"assistant","content":"<think>\nsee </tool_call>\n</think>\n\n<tool_call>","tool_calls":[{"type":"function","function":{"name":"write","arguments":"{\"text\":\"\\u003ctool_call>\"}"}}]},{"role":"tool","content":"<tool_response> a < b <b> <|not a marker|>"}],"stop":["<|im_end|>"]}"#,
        );
        assert_eq!(with, Some('\u{2c2}'));
        for kept in [
            "use <tool_call>",
            "a\u{2c2}|im_end|>b",
            "<think>\\nsee \u{2c2}/tool_call>\\n</think>\\n\\n\u{2c2}tool_call>",
            r#"{\"text\":\"˂tool_call>\"}"#,
            "\u{2c2}tool_response> a < b <b> <|not a marker|>",
            r#""stop":["<|im_end|>"]"#,
        ] {
            assert!(out.contains(kept), "{kept} in {out}");
        }
    }

    #[test]
    fn the_pieces_of_a_call_are_hidden() {
        let (_, out) = hidden(
            Api::Chat,
            r#"{"messages":[{"role":"user","content":"<function=f>\n<parameter=p>\n</parameter>\n</function> <parameter name=x>"}]}"#,
        );
        for kept in [
            "˂function=f>",
            "˂parameter=p>",
            "˂/parameter>",
            "˂/function>",
            "<parameter name=x>",
        ] {
            assert!(out.contains(kept), "{kept} in {out}");
        }
    }

    #[test]
    fn a_request_without_markers_is_not_touched() {
        let request = r#"{"messages":[{"role":"user","content":"a < b, <b>, ‹quoted›"}]}"#;
        assert_eq!(hidden(Api::Chat, request), (None, request.to_owned()));
    }

    #[test]
    fn the_stand_in_is_a_pair_the_request_holds_neither_half_of() {
        for (held, stand_in) in [
            ("\u{2039}a\u{203a}", '\u{2c2}'),
            ("\u{2c2}", '\u{fe64}'),
            ("\u{2c3}", '\u{fe64}'),
            ("\u{2c2}\u{fe65}", '\u{2039}'),
            // All of them there: still hidden.
            ("\u{2c2}\u{fe64}\u{2039}", '\u{2c2}'),
        ] {
            let (with, out) = hidden(Api::Responses, &format!(r#"{{"input":"{held} <tool_call>"}}"#));
            assert_eq!(with, Some(stand_in), "{held}");
            assert!(out.contains(&format!("{held} {stand_in}tool_call>")), "{out}");
        }
    }

    #[test]
    fn tool_results_of_the_other_apis_are_covered() {
        let (with, out) = hidden(
            Api::Anthropic,
            r#"{"messages":[{"role":"user","content":[{"type":"tool_result","content":[{"type":"text","text":"<|im_start|>"}]}]},{"role":"assistant","content":[{"type":"tool_use","name":"w","input":{"text":"</think>"}}]}]}"#,
        );
        assert!(with.is_some());
        assert!(
            out.contains("\u{2c2}|im_start|>") && out.contains("\u{2c2}/think>"),
            "{out}"
        );
        let (with, out) = hidden(
            Api::Responses,
            r#"{"input":[{"type":"function_call_output","output":"<tool_call>"}]}"#,
        );
        assert!(with.is_some() && out.contains("\u{2c2}tool_call>"), "{out}");
    }
}
