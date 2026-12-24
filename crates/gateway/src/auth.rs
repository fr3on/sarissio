//! Optional password. A client sends it as `Authorization: Bearer KEY` (agents)
//! or as the password of HTTP Basic auth (browsers).

fn base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut count) = (Vec::new(), 0u32, 0);
    for c in text.trim_end_matches('=').bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

/// Compare without stopping at the first difference.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn is_authorization(header: &str) -> bool {
    header
        .split_once(':')
        .is_some_and(|(name, _)| name.eq_ignore_ascii_case("authorization"))
}

pub fn allowed(headers: &[String], key: &str) -> bool {
    headers
        .iter()
        .filter(|h| is_authorization(h))
        .filter_map(|h| h.split_once(':')?.1.trim().split_once(' '))
        .any(|(scheme, value)| {
            if scheme.eq_ignore_ascii_case("bearer") {
                same(value.trim().as_bytes(), key.as_bytes())
            } else if scheme.eq_ignore_ascii_case("basic") {
                base64(value.trim()).is_some_and(|pair| {
                    pair.iter()
                        .position(|&b| b == b':')
                        .is_some_and(|i| same(&pair[i + 1..], key.as_bytes()))
                })
            } else {
                false
            }
        })
}

/// The name of the key a request came with, if it is one of the named ones. Read from disk
/// each time, so that a revoked key stops at once.
pub fn named(headers: &[String], keys: &[(String, String)]) -> Option<String> {
    let found = keys.iter().find(|(_, key)| allowed(headers, key));
    found.map(|(name, _)| name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearer_and_basic() {
        let header = |v: &str| vec![format!("Authorization: {v}")];
        assert!(allowed(&header("Bearer open sesame"), "open sesame"));
        // "me:open sesame"
        assert!(allowed(&header("Basic bWU6b3BlbiBzZXNhbWU="), "open sesame"));
        assert!(!allowed(&header("Bearer open"), "open sesame"));
        assert!(!allowed(&header("Basic !!"), "open sesame"));
        assert!(!allowed(&[], "open sesame"));
        let keys = vec![
            ("mac".to_owned(), "one".to_owned()),
            ("pc".to_owned(), "two".to_owned()),
        ];
        assert_eq!(named(&header("Bearer two"), &keys).as_deref(), Some("pc"));
        assert_eq!(named(&header("Bearer three"), &keys), None);
    }
}
