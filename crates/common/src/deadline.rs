//! Reading with a limit on the whole, not only on each read: a peer that sends a byte
//! now and then cannot keep a connection for ever.

use std::io::{self, Read};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// Something read off a socket: as it comes, or through TLS.
pub trait Source {
    fn socket(&self) -> &TcpStream;
    fn read_through(&self, raw: &mut Deadline<'_, TcpStream>, buffer: &mut [u8]) -> io::Result<usize>;
}

impl Source for TcpStream {
    fn socket(&self) -> &TcpStream {
        self
    }

    fn read_through(&self, raw: &mut Deadline<'_, TcpStream>, buffer: &mut [u8]) -> io::Result<usize> {
        raw.read_socket(buffer)
    }
}

pub struct Deadline<'a, S: Source = TcpStream> {
    source: &'a S,
    idle: Duration,
    until: Instant,
}

impl<'a, S: Source> Deadline<'a, S> {
    /// No single read waits longer than `idle`, and all of them end after `whole`.
    pub fn new(source: &'a S, idle: Duration, whole: Duration) -> Self {
        Self {
            source,
            idle,
            until: Instant::now() + whole,
        }
    }

    /// A new limit on the whole, counted from now.
    pub fn allow(&mut self, whole: Duration) {
        self.until = Instant::now() + whole;
    }

    fn read_socket(&self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let mut socket = self.source.socket();
        socket.set_read_timeout(Some(left.min(self.idle)))?;
        socket.read(buffer)
    }
}

impl<S: Source> Read for Deadline<'_, S> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        // The limit is put on the socket's reads, under any TLS.
        let mut raw = Deadline {
            source: self.source.socket(),
            idle: self.idle,
            until: self.until,
        };
        self.source.read_through(&mut raw, buffer)
    }
}
