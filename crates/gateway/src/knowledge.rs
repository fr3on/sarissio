//! What is known about a project, put at the end of the instructions an agent sends.
//! The studio writes one file per project the person shares; nothing else is added.

use std::path::Path;

use crate::rewrite::Api;
use sarissio_common::json::Json;

/// The most that is added to a request.
const LONGEST: u64 = 6000;

/// The name of the folder the agent says it works in.
fn project_of(prompt: &str) -> Option<&str> {
    let after = &prompt[prompt.find("orking directory:")? + "orking directory:".len()..];
    let path = after.lines().next()?.trim().trim_end_matches('/');
    let name = path.rsplit('/').next()?;
    (!name.is_empty() && !name.starts_with('.') && !name.contains('\\')).then_some(name)
}

fn text_of(value: &Json) -> String {
    match value {
        Json::String(s) => s.clone(),
        Json::Array(parts) => parts
            .iter()
            .filter_map(|p| p.get("text")?.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// `value` with `note` after its text, in the shape it already has.
fn after(value: &Json, note: &str) -> Option<Json> {
    match value {
        Json::String(s) => Some(Json::String(format!("{s}\n\n{note}"))),
        Json::Array(parts) => {
            let mut parts = parts.clone();
            parts.push(Json::Object(vec![
                ("type".into(), Json::String("text".into())),
                ("text".into(), Json::String(note.into())),
            ]));
            Some(Json::Array(parts))
        }
        _ => None,
    }
}

fn note_for(prompt: &str, folder: &Path) -> Option<String> {
    let path = folder.join(format!("{}.md", project_of(prompt)?));
    if std::fs::metadata(&path).ok()?.len() > LONGEST {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// Add what is known about the project the request comes from. True if something was added.
pub(crate) fn add(api: Api, request: &mut Json, folder: &Path) -> bool {
    let field = match api {
        Api::Chat => "messages",
        Api::Anthropic => "system",
        Api::Responses => "instructions",
    };
    let Some(value) = request.get(field) else { return false };
    if !matches!(api, Api::Chat) {
        let Some(new) = note_for(&text_of(value), folder).and_then(|note| after(value, &note)) else {
            return false;
        };
        request.set(field, new);
        return true;
    }
    let Json::Array(messages) = value else { return false };
    let mut messages = messages.clone();
    let Some(first) = messages.first_mut() else {
        return false;
    };
    let role = first.get("role").and_then(Json::as_str);
    if !matches!(role, Some("system" | "developer")) {
        return false;
    }
    let Some(content) = first.get("content") else {
        return false;
    };
    let Some(new) = note_for(&text_of(content), folder).and_then(|note| after(content, &note)) else {
        return false;
    };
    first.set("content", new);
    request.set(field, Json::Array(messages));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knowledge_follows_the_instructions_of_its_own_project_only() {
        let folder = std::env::temp_dir().join(format!("sarissio-know-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("web-shop.md"), "Prices are in cents.").unwrap();
        let mut request = Json::parse(
            r#"{"messages":[{"role":"system","content":"Working directory: /home/a/web-shop\nx"},{"role":"user","content":"hi"}]}"#,
        )
        .unwrap();
        assert!(add(Api::Chat, &mut request, &folder));
        let mut text = String::new();
        request.write(&mut text);
        assert!(text.contains("Prices are in cents."));
        let mut other = Json::parse(r#"{"system":"Working directory: /home/a/other"}"#).unwrap();
        assert!(!add(Api::Anthropic, &mut other, &folder));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
