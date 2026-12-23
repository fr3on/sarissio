//! The one list of what may be asked for. Anything not here is refused.

/// What may be asked of the model server. Its admin routes (reload, adapters,
/// fleet control) share the port and must not be reachable from the network.
const PASSED_ON: [(&str, &str); 11] = [
    ("GET", "/health"),
    ("GET", "/v1/models"),
    ("GET", "/metrics"),
    ("POST", "/v1/chat/completions"),
    ("POST", "/v1/chat/completions/input_tokens"),
    ("POST", "/v1/completions"),
    ("POST", "/v1/messages"),
    ("POST", "/v1/messages/count_tokens"),
    // Codex speaks only this one.
    ("POST", "/v1/responses"),
    ("POST", "/v1/embeddings"),
    // Asked of a decision model loaded beside the chat model.
    ("POST", "/v1/systemone"),
];

#[derive(Debug, PartialEq)]
pub enum Route {
    /// `/health` opened in a browser.
    HealthPage,
    StatusPage,
    StatusJson,
    /// Passed on to the model server.
    Engine,
    WrongMethod,
    Unknown,
}

impl Route {
    /// Health stays open so that scripts can tell the server is up; all else needs the key.
    pub fn open(path: &str) -> bool {
        path == "/health"
    }

    /// The method a known path is asked with.
    pub fn method(path: &str) -> &'static str {
        let path = path.split('?').next().unwrap_or_default();
        PASSED_ON
            .iter()
            .find(|(_, known)| *known == path)
            .map_or("POST", |(method, _)| method)
    }

    pub fn of(method: &str, path: &str, headers: &[String]) -> Route {
        match (method, path) {
            ("GET", "/health") if wants_page(headers) => return Route::HealthPage,
            ("GET", "/" | "/status") => return Route::StatusPage,
            ("GET", "/status.json") => return Route::StatusJson,
            _ => {}
        }
        // Clients add queries (Claude Code asks for ?beta=true); the path decides.
        let path = path.split('?').next().unwrap_or_default();
        if PASSED_ON.contains(&(method, path)) {
            Route::Engine
        } else if PASSED_ON.iter().any(|(_, known)| *known == path) {
            Route::WrongMethod
        } else {
            Route::Unknown
        }
    }
}

/// Browsers ask for HTML by name; agents, `curl` and scripts do not.
fn wants_page(headers: &[String]) -> bool {
    headers.iter().any(|h| {
        h.split_once(':')
            .is_some_and(|(name, value)| name.trim().eq_ignore_ascii_case("accept") && value.contains("text/html"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_gets_a_page_and_a_program_the_server() {
        let browser = ["Accept: text/html,application/xhtml+xml".to_owned()];
        let script = ["Accept: */*".to_owned()];
        assert_eq!(Route::of("GET", "/health", &browser), Route::HealthPage);
        assert_eq!(Route::of("GET", "/health", &script), Route::Engine);
        assert_eq!(Route::of("GET", "/health", &[]), Route::Engine);
        assert_eq!(Route::of("GET", "/v1/models", &browser), Route::Engine);
        assert_eq!(Route::of("POST", "/v1/messages?beta=true", &[]), Route::Engine);
        assert_eq!(Route::of("POST", "/v1/responses", &[]), Route::Engine);
        assert_eq!(Route::of("GET", "/v1/messages", &browser), Route::WrongMethod);
        assert_eq!(Route::of("POST", "/reload", &[]), Route::Unknown);
    }
}
