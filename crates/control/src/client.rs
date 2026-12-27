//! Talking to the engine and the gateway on this machine.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use sarissio_common::json::Json;

/// A small HTTP/1.0 call (so the answer is never chunked); the JSON body of a 2xx reply.
pub fn fetch(address: &str, path: &str, body: Option<&str>, limit: Duration) -> Option<Json> {
    fetch_as(address, path, body, limit, "")
}

pub fn fetch_as(address: &str, path: &str, body: Option<&str>, limit: Duration, key: &str) -> Option<Json> {
    Json::parse(&text(address, path, body, limit, key)?)
}

/// The same call, for an answer that is not JSON.
pub fn text(address: &str, path: &str, body: Option<&str>, limit: Duration, key: &str) -> Option<String> {
    let auth = if key.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {key}\r\n")
    };
    let socket = address.parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&socket, Duration::from_secs(3)).ok()?;
    stream.set_read_timeout(Some(limit)).ok()?;
    let request = match body {
        Some(body) => format!(
            "POST {path} HTTP/1.0\r\nHost: {address}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ),
        None => format!("GET {path} HTTP/1.0\r\nHost: {address}\r\n{auth}\r\n"),
    };
    stream.write_all(request.as_bytes()).ok()?;
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).ok()?;
    let reply = String::from_utf8_lossy(&reply);
    let (head, body) = reply.split_once("\r\n\r\n")?;
    head.split_whitespace()
        .nth(1)?
        .starts_with('2')
        .then(|| body.to_owned())
}
