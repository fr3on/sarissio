//! Removes keys, tokens and passwords by pattern. Patterns can miss things.
//! Six passes, in this order, each over the result of the one before.

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Bytes from the start of `text` whose characters all pass, and how many characters.
fn run(text: &str, keep: impl Fn(char) -> bool) -> (usize, usize) {
    let mut count = 0;
    for (at, c) in text.char_indices() {
        if !keep(c) {
            return (at, count);
        }
        count += 1;
    }
    (text.len(), count)
}

fn starts_ignoring_case(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len() && text.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

/// Replace every match. `find` is asked at each place (with the character before it)
/// and answers (bytes matched, what to put there).
fn pass(text: String, find: impl Fn(&str, Option<char>) -> Option<(usize, String)>) -> String {
    let mut out = String::new();
    let (mut at, mut kept, mut before) = (0, 0, None);
    while let Some(c) = text[at..].chars().next() {
        if let Some((len, new)) = find(&text[at..], before) {
            out.push_str(&text[kept..at]);
            out.push_str(&new);
            before = text[at..at + len].chars().next_back();
            at += len;
            kept = at;
        } else {
            before = Some(c);
            at += c.len_utf8();
        }
    }
    if kept == 0 {
        return text;
    }
    out.push_str(&text[kept..]);
    out
}

/// "-----BEGIN ... PRIVATE KEY-----" (or END): its length.
fn key_line(text: &str, which: &str) -> Option<usize> {
    let rest = text.strip_prefix("-----")?.strip_prefix(which)?;
    let (len, _) = run(rest, |c| c.is_ascii_uppercase() || c == ' ');
    (rest[..len].ends_with("PRIVATE KEY") && rest[len..].starts_with("-----")).then_some(5 + which.len() + len + 5)
}

fn private_key(text: &str, _: Option<char>) -> Option<(usize, String)> {
    let mut len = key_line(text, "BEGIN ")?;
    // To the END line, or to the end of the text if it was cut off.
    loop {
        let Some(at) = text[len..].find("-----END ") else {
            len = text.len();
            break;
        };
        if let Some(end) = key_line(&text[len + at..], "END ") {
            len += at + end;
            break;
        }
        len += at + 1;
    }
    Some((len, "[private key removed]".into()))
}

/// Keys with a known beginning.
fn token(text: &str, before: Option<char>) -> Option<(usize, String)> {
    if before.is_some_and(word) {
        return None;
    }
    let alnum = |c: char| c.is_ascii_alphanumeric();
    let dashed = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let wide = |c: char| word(c) || c == '-';
    let upper = |c: char| c.is_ascii_digit() || c.is_ascii_uppercase();
    type Class<'a> = &'a dyn Fn(char) -> bool;
    let mut shapes: Vec<(String, Class, usize, usize)> = vec![
        ("sk-".into(), &dashed, 16, usize::MAX),
        ("hf_".into(), &alnum, 20, usize::MAX),
        ("github_pat_".into(), &word, 20, usize::MAX),
        ("AKIA".into(), &upper, 16, 16),
        ("AIza".into(), &dashed, 30, usize::MAX),
    ];
    shapes.extend(
        "pousr"
            .chars()
            .map(|c| (format!("gh{c}_"), &alnum as Class, 20, usize::MAX)),
    );
    shapes.extend(
        "abprs"
            .chars()
            .map(|c| (format!("xox{c}-"), &wide as Class, 10, usize::MAX)),
    );
    for (prefix, class, least, most) in shapes {
        if let Some(rest) = text.strip_prefix(prefix.as_str()) {
            let (mut len, mut count) = run(rest, class);
            if count > most {
                len = crate::jv::head(rest, most).len();
                count = most;
            }
            if count >= least {
                return Some((prefix.len() + len, "[token removed]".into()));
            }
        }
    }
    None
}

/// A signed web token: three long parts with dots between.
fn jwt(text: &str, before: Option<char>) -> Option<(usize, String)> {
    let mut rest = text.strip_prefix("eyJ").filter(|_| !before.is_some_and(word))?;
    for part in 0..3 {
        if part > 0 {
            rest = rest.strip_prefix('.')?;
        }
        let (len, count) = run(rest, |c| word(c) || c == '-');
        if count < 8 {
            return None;
        }
        rest = &rest[len..];
    }
    Some((text.len() - rest.len(), "[token removed]".into()))
}

/// `password = value`, `"apiKey": "value"`, `Authorization: Bearer value` and the like.
fn named(text: &str, before: Option<char>) -> Option<(usize, String)> {
    let name = |c: char| word(c) || c == '-';
    if before.is_some_and(name) {
        return None; // only from the start of a name
    }
    let (len, _) = run(text, name);
    let lower = text[..len].to_ascii_lowercase();
    const NAMES: [&str; 8] = [
        "password",
        "passwd",
        "secret",
        "token",
        "apikey",
        "api_key",
        "api-key",
        "authorization",
    ];
    if !NAMES.iter().any(|n| lower.contains(n)) {
        return None;
    }
    let skip = |at: usize| at + run(&text[at..], space).0;
    let quote = |at: usize| at + usize::from(text[at..].starts_with(['"', '\'']));
    let at = skip(quote(len));
    if !text[at..].starts_with([':', '=']) {
        return None;
    }
    let at = skip(at + 1);
    // With "bearer " in front of the value, or with it being the value.
    let bearer = (starts_ignoring_case(&text[at..], "bearer") && skip(at + 6) > at + 6).then(|| skip(at + 6));
    for kept in bearer.into_iter().chain([at]) {
        let value = quote(kept);
        let (len, count) = run(&text[value..], |c| !space(c) && !"\"',;".contains(c));
        if count >= 6 {
            return Some((value + len, format!("{}[removed]", &text[..kept])));
        }
    }
    None
}

fn bearer(text: &str, before: Option<char>) -> Option<(usize, String)> {
    if before.is_some_and(word) || !starts_ignoring_case(text, "bearer") {
        return None;
    }
    let gap = run(&text[6..], space).0;
    let (len, count) = run(&text[6 + gap..], |c| word(c) || c == '.' || c == '-');
    (gap > 0 && count >= 16).then(|| (6 + gap + len, format!("{}[removed]", &text[..6 + gap])))
}

/// The password in `scheme://user:password@host`.
fn address(text: &str, _: Option<char>) -> Option<(usize, String)> {
    let rest = text.strip_prefix("://")?;
    let (user, _) = run(rest, |c| !space(c) && !"/:@".contains(c));
    let after = rest[user..].strip_prefix(':').filter(|_| user > 0)?;
    let (secret, _) = run(after, |c| !space(c) && !"/@".contains(c));
    (secret > 0 && after[secret..].starts_with('@'))
        .then(|| (3 + user + 1 + secret + 1, format!("://{}:[removed]@", &rest[..user])))
}

pub fn redact(text: &str) -> String {
    [private_key, token, jwt, named, bearer, address]
        .into_iter()
        .fold(text.to_owned(), pass)
}
