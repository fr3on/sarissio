//! Short ways to read and build the proxy's `Json`.
pub use agent_proxy::json::Json;

/// The string under `key`, or "".
pub fn text<'a>(v: &'a Json, key: &str) -> &'a str {
    v.get(key).and_then(Json::as_str).unwrap_or("")
}

/// The list under `key`, or none.
pub fn list<'a>(v: &'a Json, key: &str) -> &'a [Json] {
    match v.get(key) {
        Some(Json::Array(items)) => items,
        _ => &[],
    }
}

pub fn truthy(v: Option<&Json>) -> bool {
    match v {
        None | Some(Json::Null) | Some(Json::Bool(false)) => false,
        Some(Json::Bool(true)) => true,
        Some(Json::Number(n)) => n.parse::<f64>().is_ok_and(|n| n != 0.0),
        Some(Json::String(s)) => !s.is_empty(),
        Some(Json::Array(a)) => !a.is_empty(),
        Some(Json::Object(o)) => !o.is_empty(),
    }
}

pub fn s(value: impl Into<String>) -> Json {
    Json::String(value.into())
}

pub fn n(value: impl std::fmt::Display) -> Json {
    Json::Number(value.to_string())
}

pub fn obj<const N: usize>(fields: [(&str, Json); N]) -> Json {
    Json::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

pub fn error(message: impl Into<String>) -> Json {
    obj([("error", s(message))])
}

pub fn out(v: &Json) -> String {
    let mut text = String::new();
    v.write(&mut text);
    text
}

/// The first `count` characters (not bytes).
pub fn head(text: &str, count: usize) -> &str {
    match text.char_indices().nth(count) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

/// The last `count` characters.
pub fn tail(text: &str, count: usize) -> &str {
    let skip = text.chars().count().saturating_sub(count);
    &text[head(text, skip).len()..]
}

/// The text in pieces of at most `size` characters.
pub fn pieces(mut text: &str, size: usize) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        (!text.is_empty()).then(|| {
            let piece = head(text, size);
            text = &text[piece.len()..];
            piece
        })
    })
}
