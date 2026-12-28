//! Which names in a `Host` header are this server's own.

use std::net::IpAddr;

/// Endings no one outside can point at an address of their choosing.
const PRIVATE: [&str; 6] = [".localhost", ".local", ".lan", ".internal", ".home.arpa", ".ts.net"];

/// An address, a name that cannot be registered, this machine's name, or one given with `--name`.
pub fn ours(host: &str, names: &[String]) -> bool {
    let name = bare(host);
    // Programs that send no name are not browsers.
    if name.is_empty() || name.parse::<IpAddr>().is_ok() {
        return true;
    }
    let name = name.to_ascii_lowercase();
    let machine = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    !name.contains('.')
        || PRIVATE.iter().any(|end| name.ends_with(end))
        || name.eq_ignore_ascii_case(machine.trim())
        || names.iter().any(|known| bare(known).eq_ignore_ascii_case(&name))
}

/// Without the port, the brackets of an IPv6 address and a final dot.
fn bare(host: &str) -> &str {
    let host = match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or(rest),
        None => match host.split_once(':') {
            Some((name, port)) if !port.contains(':') => name,
            _ => host,
        },
    };
    host.trim_end_matches('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_domain_someone_else_could_own_is_not_ours() {
        let names = vec!["ai.example.com".to_owned()];
        for host in [
            "",
            "127.0.0.1:25601",
            "10.0.0.5",
            "[::1]:25601",
            "localhost:25601",
            "gpu-box:25601",
            "gpu-box.local.:25601",
            "box.tail1234.ts.net",
            "AI.Example.com:443",
        ] {
            assert!(ours(host, &names), "{host}");
        }
        for host in [
            "evil.example",
            "rebind.attacker.com:25601",
            "localhost.attacker.com",
            "ai.example.com.evil.io",
        ] {
            assert!(!ours(host, &names), "{host}");
        }
    }
}
