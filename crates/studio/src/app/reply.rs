//! Writing an answer, with the same safety headers on every one.

use std::io::Write;
use std::net::TcpStream;

pub(crate) const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'";

pub(crate) fn reply(stream: &TcpStream, status: &str, kind: &str, data: &[u8]) -> std::io::Result<()> {
    answer_with(stream, status, kind, data, None)
}

pub(crate) fn answer_with(
    mut stream: &TcpStream,
    status: &str,
    kind: &str,
    data: &[u8],
    extra: Option<String>,
) -> std::io::Result<()> {
    let extra = extra.unwrap_or_default(); // whole header lines
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n{extra}\
         Content-Security-Policy: {CSP}\r\nX-Frame-Options: DENY\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        data.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(data)
}
