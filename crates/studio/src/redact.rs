//! Removes keys, tokens and passwords by pattern. Patterns can miss things.
//! Seven passes, in this order, each over the result of the one before.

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
    (rest[..len].trim_end_matches(" BLOCK").ends_with("PRIVATE KEY") && rest[len..].starts_with("-----"))
        .then_some(5 + which.len() + len + 5)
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
        // The gateway's own keys, and other common ones.
        ("sr-".into(), &alnum, 40, usize::MAX),
        ("sk_live_".into(), &alnum, 16, usize::MAX),
        ("sk_test_".into(), &alnum, 16, usize::MAX),
        ("npm_".into(), &alnum, 30, usize::MAX),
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
    // A quote may be written escaped, as in the JSON inside a shell command.
    let quote = |at: usize| {
        let rest = &text[at..];
        if rest.starts_with("\\\"") || rest.starts_with("\\'") {
            at + 2
        } else {
            at + usize::from(rest.starts_with(['"', '\'']))
        }
    };
    // The secret at `from`, if what is there is long enough to be one.
    let value = |from: usize| {
        let start = quote(from);
        let (len, count) = run(&text[start..], |c| !space(c) && !"\"',;".contains(c));
        (count >= 6).then(|| (start + len, format!("{}[removed]", &text[..from])))
    };
    let at = skip(quote(len));
    if !text[at..].starts_with([':', '=']) {
        // `--password value`: only as a flag, so ordinary sentences stay whole.
        let flag = lower.starts_with("--") && NAMES.iter().any(|n| lower.ends_with(n));
        let from = skip(len);
        if !flag || from == len || text[from..].starts_with(['-', '<', '$']) {
            return None;
        }
        return value(from);
    }
    let at = skip(at + 1);
    // Behind a word that says what kind it is, the secret is what follows that word. The
    // word may sit inside the quotes: "Authorization": "Bearer value".
    let open = quote(at);
    let scheme = ["bearer", "basic", "token"]
        .into_iter()
        .find(|word| starts_ignoring_case(&text[open..], word) && skip(open + word.len()) > open + word.len());
    value(scheme.map_or(at, |word| skip(open + word.len())))
}

fn bearer(text: &str, before: Option<char>) -> Option<(usize, String)> {
    if before.is_some_and(word) || !starts_ignoring_case(text, "bearer") {
        return None;
    }
    let gap = run(&text[6..], space).0;
    if gap == 0 {
        return None; // checked first: `bearer-bearer-...` would be read again at each one
    }
    let (len, count) = run(&text[6 + gap..], |c| word(c) || c == '.' || c == '-');
    (count >= 16).then(|| (6 + gap + len, format!("{}[removed]", &text[..6 + gap])))
}

/// The password in `scheme://user:password@host`.
fn address(text: &str, _: Option<char>) -> Option<(usize, String)> {
    let rest = text.strip_prefix("://")?;
    let (user, _) = run(rest, |c| !space(c) && !"/:@".contains(c));
    let after = rest[user..].strip_prefix(':')?; // the name may be empty: redis://:secret@host
    let (secret, _) = run(after, |c| !space(c) && !"/@".contains(c));
    (secret > 0 && after[secret..].starts_with('@'))
        .then(|| (3 + user + 1 + secret + 1, format!("://{}:[removed]@", &rest[..user])))
}

/// A password as a command takes it, quoted or bare: where it starts and how long it is.
/// A variable (`$PASS`) or an earlier removal is not one.
fn argument(text: &str) -> Option<(usize, usize)> {
    let quoted = ["\\\"", "\\'", "\"", "'"].into_iter().find(|q| text.starts_with(q));
    let start = quoted.map_or(0, str::len);
    let rest = &text[start..];
    let len = match quoted {
        Some(q) => rest.find(q).filter(|&at| !rest[..at].contains('\n'))?,
        None => run(rest, |c| !space(c) && !"\"';|&)`".contains(c)).0,
    };
    (len > 0 && !rest.starts_with(['$', '[', '<', '-'])).then_some((start, len))
}

/// Passwords given to commands: `sshpass -p`, `echo .. | sudo -S`, `curl -u name:..` and
/// variables such as `SSHPASS=` or `SMTP_PASS=`.
fn command(text: &str, before: Option<char>) -> Option<(usize, String)> {
    let gap = |at: usize| at + run(&text[at..], space).0;
    let removed = |from: usize| {
        let (start, len) = argument(&text[from..])?;
        Some((from + start + len, format!("{}[removed]", &text[..from + start])))
    };
    if before.is_some_and(word) {
        return None;
    }
    if text.starts_with("sshpass") {
        let flag = gap(7);
        return text[flag..].starts_with("-p").then(|| removed(gap(flag + 2)))?;
    }
    if text.starts_with("echo ") {
        let from = gap(4);
        let (start, len) = argument(&text[from..])?;
        let after = &text[from + start + len..];
        let after = after.trim_start_matches(['"', '\'', '\\']).trim_start();
        let sudo = after.strip_prefix('|')?.trim_start().strip_prefix("sudo")?;
        let flags = sudo.split_whitespace().next()?;
        return (flags.starts_with('-') && flags.contains('S'))
            .then(|| (from + start + len, format!("{}[removed]", &text[..from + start])));
    }
    if (text.starts_with("-u ") || text.starts_with("--user ")) && before.is_some_and(space) {
        let from = gap(text.find(' ')?);
        let from = from + usize::from(text[from..].starts_with(['"', '\'']));
        let (name, _) = run(&text[from..], |c| !space(c) && !":\"'/".contains(c));
        let secret = text[from + name..].strip_prefix(':').filter(|_| name > 0)?;
        let (len, _) = run(secret, |c| !space(c) && !"\"'".contains(c));
        // `docker run -u 1000:1000` is a user and a group.
        let password = len > 0 && !secret.starts_with(['$', '[']) && !secret[..len].chars().all(|c| c.is_ascii_digit());
        return password.then(|| (from + name + 1 + len, format!("{}[removed]", &text[..from + name + 1])));
    }
    let (len, _) = run(text, |c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    if (text[..len].ends_with("PASS") || text[..len].ends_with("_PWD")) && text[len..].starts_with('=') {
        return removed(len + 1);
    }
    None
}

pub fn redact(text: &str) -> String {
    [private_key, token, jwt, command, named, bearer, address]
        .into_iter()
        .fold(text.to_owned(), pass)
}

#[cfg(test)]
mod tests {
    // The secrets are made up and built here, so no scanner takes this file for a leak.
    use super::redact;

    fn made(prefix: &str, unit: &str, length: usize) -> String {
        format!(
            "{prefix}{}",
            unit.repeat(length).chars().take(length).collect::<String>()
        )
    }

    #[track_caller]
    fn gone(text: &str, secret: &str) {
        let out = redact(text);
        assert!(!out.contains(secret), "{text:?} became {out:?}");
    }

    #[track_caller]
    fn kept(text: &str) {
        assert_eq!(redact(text), text);
    }

    #[test]
    fn known_beginnings_from_their_shortest_length() {
        for (prefix, least) in [
            ("sk-", 16),
            ("hf_", 20),
            ("github_pat_", 20),
            ("ghp_", 20),
            ("gho_", 20),
            ("ghs_", 20),
            ("AIza", 30),
            ("xoxb-", 10),
        ] {
            let secret = made(prefix, "a1B2", least);
            gone(&format!("use {secret} now"), &secret);
            kept(&format!("use {} now", made(prefix, "a1B2", least - 1)));
        }
        let aws = made("AKIA", "A1B2", 16);
        gone(&format!("id {aws}."), &aws);
        kept("the word task-list-of-things-to-do is not a key");
    }

    #[test]
    fn signed_tokens_and_private_keys() {
        let jwt = format!(
            "{}.{}.{}",
            made("eyJ", "a1", 12),
            made("", "b2", 12),
            made("", "c3", 12)
        );
        gone(&format!("cookie {jwt};"), &jwt);
        let body = made("", "MIIfake", 40);
        let begin = format!("-----BEGIN {} KEY-----", "OPENSSH PRIVATE");
        let end = format!("-----END {} KEY-----", "OPENSSH PRIVATE");
        let whole = redact(&format!("a\n{begin}\n{body}\n{end}\nb"));
        assert!(!whole.contains(&body) && whole.ends_with("\nb"), "{whole}");
        gone(&format!("{begin}\n{body}"), &body); // cut off before the end
    }

    #[test]
    fn named_values_headers_and_addresses() {
        let secret = made("", "q7Zk", 12);
        for text in [
            format!("password={secret}"),
            format!("DB_PASSWORD: '{secret}'"),
            format!("{{\"apiKey\": \"{secret}\"}}"),
            format!("Authorization: Bearer {secret}{secret}"),
            format!("send bearer {secret}{secret} along"),
            format!("postgres://app:{secret}@db/x"),
            format!("كلمة السر password={secret} قررنا"),
        ] {
            gone(&text, &secret);
        }
    }

    #[test]
    fn named_values_in_other_shapes() {
        let secret = made("", "q7Zk", 12);
        for text in [
            format!("Authorization: Basic {secret}"),
            format!("Authorization: Token {secret}"),
            format!("redis://:{secret}@cache:6379"),
            format!(r#"curl -d "{{\"password\":\"{secret}\"}}""#),
            format!("login --password {secret} --user me"),
            format!("tool --api-key '{secret}'"),
        ] {
            gone(&text, &secret);
        }
    }

    #[test]
    fn quoted_headers() {
        let secret = made("", "q7Zk", 24);
        for scheme in ["Bearer", "Basic", "Token"] {
            for text in [
                format!("\"Authorization\": \"{scheme} {secret}\""),
                format!("'Authorization': '{scheme} {secret}'"),
                format!(r#"-d "{{\"Authorization\":\"{scheme} {secret}\"}}""#),
                format!("Authorization = \"{scheme} {secret}\""),
            ] {
                gone(&text, &secret);
            }
        }
    }

    #[test]
    fn passwords_given_to_commands() {
        // Short and with marks in it, as real ones are.
        let secret = made("", "Qz;7!k", 7);
        for text in [
            format!("sshpass -p '{secret}' ssh me@host"),
            format!("sshpass -p'{secret}' scp a b:"),
            format!(r#"run "sshpass -p \"{secret}\" ssh h""#),
            format!("SSHPASS='{secret}' sshpass -e ssh h"),
            format!("export SMTP_PASS=\"{secret}\""),
            format!("echo '{secret}' | sudo -S apt update"),
            format!("ssh h \"echo '{secret}' | sudo -kS true\""),
            format!("curl -s -u admin:{} https://x", made("", "w9Lm", 9)),
        ] {
            gone(&text, if text.starts_with("curl") { "w9Lmw9Lmw" } else { &secret });
        }
        let out = redact(&format!("sshpass -p '{secret}' ssh me@host 'ls'"));
        assert_eq!(out, "sshpass -p '[removed]' ssh me@host 'ls'");
        for text in [
            "sshpass -p \"$PASS\" ssh h",
            "sshpass -e ssh h",
            "sshpass -p '[removed]' ssh h",
            "docker run -u 1000:1000 img",
            "curl -u \"$USER:$KEY\" url",
            "echo 'done' | tee log",
            "OLDPWD=/var/tmp/work",
            "BYPASS_CACHE=1 make",
        ] {
            kept(text);
        }
    }

    #[test]
    fn ordinary_text_is_left_alone() {
        for text in [
            "the password field needs a label",
            "a token is a piece of text",
            "run with --password-stdin and type it",
            "Authorization: Bearer <key>",
            "open http://localhost:25600/settings",
            "ssh user@host",
            "تغيير كلمة المرور من الإعدادات",
        ] {
            kept(text);
        }
    }
}

#[cfg(test)]
mod own_key {
    #[test]
    fn a_bare_gateway_key_is_removed() {
        let key = format!("sr-{}", "0a".repeat(24));
        assert!(!super::redact(&format!("use {key} now")).contains(&key));
    }
}
