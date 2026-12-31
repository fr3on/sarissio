//! Just enough HTTP/1.1: read one request, send it upstream, and relay the
//! response bytes as they arrive so streaming keeps working.

use crate::hold::{Gate, Holder};
use crate::usage::Usage;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::thread;
use std::time::{Duration, Instant};

use sarissio_common::deadline::Deadline;
use sarissio_common::tls::Conn;

const MAX_HEAD: u64 = 64 * 1024;
const MAX_BODY: usize = 64 * 1024 * 1024;
const HEAD_TIME: Duration = Duration::from_secs(30);
const BODY_TIME: Duration = Duration::from_secs(300);
const CONNECT: Duration = Duration::from_secs(5);

pub struct Request {
    pub method: String,
    pub path: String,
    /// Header lines, without the ones this gateway rewrites.
    pub headers: Vec<String>,
    pub body: Vec<u8>,
}

/// A request whose body has not been read yet.
pub struct Head<'a> {
    pub method: String,
    pub path: String,
    pub headers: Vec<String>,
    length: usize,
    /// The client holds the body back until it is told to send it.
    pub continues: bool,
    reader: BufReader<Deadline<'a, Conn>>,
    pub host: String,
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

pub fn read_head(stream: &Conn) -> io::Result<Head<'_>> {
    let idle = stream.tcp().read_timeout()?.unwrap_or(HEAD_TIME);
    let mut reader = BufReader::new(Deadline::new(stream, idle, HEAD_TIME));
    let mut head = (&mut reader).take(MAX_HEAD);
    let mut line = String::new();
    head.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().ok_or_else(|| invalid("no method"))?.to_owned();
    let path = parts.next().ok_or_else(|| invalid("no path"))?.to_owned();

    let (mut headers, mut length, mut host) = (Vec::new(), None, String::new());
    let mut continues = false;
    loop {
        line.clear();
        if head.read_line(&mut line)? == 0 {
            return Err(invalid("headers cut short"));
        }
        let header = line.trim_end();
        if header.is_empty() {
            break;
        }
        // A stray control character could start a second header upstream.
        if header.chars().any(|c| c.is_control() && c != '\t') {
            return Err(invalid("header"));
        }
        let (name, value) = header.split_once(':').ok_or_else(|| invalid("header"))?;
        // `Content-Length :` would pass the match below and be read upstream.
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
        {
            return Err(invalid("header name"));
        }
        match name.to_ascii_lowercase().as_str() {
            "content-length" => {
                let value = value.trim().parse().map_err(|_| invalid("length"))?;
                if length.replace(value).is_some_and(|old| old != value) {
                    return Err(invalid("two lengths"));
                }
            }
            "transfer-encoding" => return Err(invalid("chunked requests are not supported")),
            "host" => host = value.trim().to_owned(),
            "connection" => {}
            "expect" => continues = value.trim().eq_ignore_ascii_case("100-continue"),
            _ => headers.push(header.to_owned()),
        }
    }
    let length = length.unwrap_or(0);
    if length > MAX_BODY {
        return Err(invalid("request too large"));
    }
    Ok(Head {
        method,
        path,
        headers,
        length,
        continues,
        reader,
        host,
    })
}

impl Head<'_> {
    pub fn read_body(mut self) -> io::Result<Request> {
        // Grow with what arrives rather than trusting the announced length.
        let mut body = Vec::new();
        self.reader.get_mut().allow(BODY_TIME);
        (&mut self.reader).take(self.length as u64).read_to_end(&mut body)?;
        if body.len() != self.length {
            return Err(invalid("body cut short"));
        }
        Ok(Request {
            method: self.method,
            path: self.path,
            headers: self.headers,
            body,
        })
    }
}

/// The most of an answer kept to be looked over.
const KEPT: usize = 4 << 20;

/// How a forwarded request went.
#[derive(Default)]
pub struct Outcome {
    /// Time to the first byte of the answer's body.
    pub first_byte: Option<Duration>,
    pub status: Option<u16>,
    pub error: Option<io::Error>,
}

/// The status code, if `data` starts like an HTTP response.
pub(crate) fn status_of(data: &[u8]) -> Option<u16> {
    let line = data.strip_prefix(b"HTTP/1.")?;
    std::str::from_utf8(line.get(2..5)?).ok()?.parse().ok()
}

fn connect(upstream: &str) -> io::Result<TcpStream> {
    let mut last = invalid("no address for the model server");
    for address in upstream.to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, CONNECT) {
            Ok(server) => return Ok(server),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Send the request to `upstream` and copy the whole response to `client`.
/// The client stays open, so the caller can still answer if nothing came back.
#[allow(clippy::too_many_arguments)] // one call, all of it its own
pub fn forward(
    client: &Conn,
    upstream: &str,
    request: &Request,
    keep: Option<&mut Vec<u8>>,
    usage: &mut Usage,
    on_first: &dyn Fn(),
    gate: Option<Gate>,
    stand_in: Option<char>,
) -> Outcome {
    let mut outcome = Outcome::default();
    if let Err(e) = relay(
        client,
        upstream,
        request,
        &mut outcome,
        keep,
        usage,
        on_first,
        gate,
        stand_in,
    ) {
        outcome.error = Some(e);
    }
    outcome
}

#[allow(clippy::too_many_arguments)] // one call, all of it its own
fn relay(
    mut client: &Conn,
    upstream: &str,
    request: &Request,
    outcome: &mut Outcome,
    mut keep: Option<&mut Vec<u8>>,
    usage: &mut Usage,
    on_first: &dyn Fn(),
    gate: Option<Gate>,
    stand_in: Option<char>,
) -> io::Result<()> {
    let mut restorer = stand_in.map(Holder::restoring);
    let mut holder = gate.map(Holder::new);
    let start = Instant::now();
    let mut server = connect(upstream)?;
    let mut head = format!(
        "{} {} HTTP/1.1\r\nHost: {upstream}\r\nConnection: close\r\nContent-Length: {}\r\n",
        request.method,
        request.path,
        request.body.len()
    );
    for header in &request.headers {
        head.push_str(header);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    server.write_all(head.as_bytes())?;
    server.write_all(&request.body)?;

    // The server may stay silent for minutes while reading a prompt, so watch the
    // client too: closing the server connection is what cancels the work.
    // The watcher only waits for the client to close, so it reads under any TLS.
    let mut watched = client.tcp().try_clone()?;
    let cancel = server.try_clone()?;
    let watcher = thread::Builder::new().spawn(move || {
        let mut sink = [0u8; 512];
        while matches!(watched.read(&mut sink), Ok(n) if n > 0) {}
        let _ = cancel.shutdown(Shutdown::Both);
    })?;

    let mut buffer = [0u8; 16 * 1024];
    let (mut seen, mut in_body) = (Vec::new(), false);
    let mut told = false;
    let relayed = loop {
        if !told && outcome.first_byte.is_some() {
            told = true;
            on_first();
        }
        match server.read(&mut buffer) {
            Ok(0) if outcome.status.is_none() => break Err(invalid("closed without an answer")),
            Ok(0) => break Ok(()),
            Ok(n) => {
                let data = &buffer[..n];
                usage.feed(data);
                if !in_body {
                    // Headers can arrive long before the answer itself.
                    seen.extend_from_slice(data);
                    outcome.status = status_of(&seen);
                    if let Some(end) = seen.windows(4).position(|w| w == b"\r\n\r\n") {
                        in_body = true;
                        if seen.len() > end + 4 {
                            outcome.first_byte = Some(start.elapsed());
                        }
                        seen = Vec::new();
                    } else if seen.len() > MAX_HEAD as usize {
                        break Err(invalid("answer headers too long"));
                    }
                } else {
                    outcome.first_byte.get_or_insert_with(|| start.elapsed());
                }
                let restored;
                let data = match &mut restorer {
                    Some(restorer) => {
                        restored = restorer.feed(data);
                        if restorer.too_large() {
                            break Err(invalid("answer too large to restore"));
                        }
                        &restored[..]
                    }
                    None => data,
                };
                // Kept as the agent will run it: restored, and before any of it is held back.
                if let Some(keep) = keep.as_deref_mut().filter(|k| k.len() < KEPT) {
                    keep.extend_from_slice(data);
                }
                let ready;
                let data = match &mut holder {
                    Some(holder) => {
                        ready = holder.feed(data);
                        if holder.too_large() {
                            break Err(invalid("answer too large to check"));
                        }
                        &ready[..]
                    }
                    None => data,
                };
                if let Err(e) = client.write_all(data) {
                    break Err(e);
                }
                // Bytes have reached the client: too late to send an error page.
                if in_body {
                    outcome.first_byte.get_or_insert_with(|| start.elapsed());
                }
            }
            Err(e) => break Err(e),
        }
    };
    // A reply cut short is not judged, so what was kept back of it is not sent.
    let relayed = relayed.and_then(|()| {
        let mut last = restorer.map(Holder::finish).unwrap_or_default();
        if let Some(keep) = keep.filter(|k| k.len() < KEPT) {
            keep.extend_from_slice(&last);
        }
        if let Some(mut holder) = holder {
            last = holder.feed(&last);
            last.extend(holder.finish());
        }
        client.write_all(&last)
    });
    // Stops the watcher without closing our side to the client.
    client.shutdown(Shutdown::Read);
    let _ = watcher.join();
    relayed
}

/// Close after refusing a request that was not read to its end: closing with
/// bytes unread resets the connection and the client may never see why.
pub fn linger(client: &Conn) {
    client.shutdown(Shutdown::Write);
    let mut client = client.tcp();
    let deadline = Instant::now() + Duration::from_millis(200);
    let _ = client.set_read_timeout(Some(Duration::from_millis(100)));
    let mut sink = [0u8; 4096];
    while Instant::now() < deadline && matches!(client.read(&mut sink), Ok(n) if n > 0) {}
}

pub fn close(client: &Conn) {
    client.shutdown(Shutdown::Both);
}

pub fn respond(mut client: &Conn, status: &str, headers: &str, body: &str) {
    let _ = write!(
        client,
        "HTTP/1.1 {status}\r\n{headers}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
}

pub fn respond_error(client: &Conn, status: &str, message: &str) {
    let body = format!("{{\"error\":{{\"message\":\"sarissio: {message}\"}}}}");
    respond(client, status, "Content-Type: application/json\r\n", &body);
}
