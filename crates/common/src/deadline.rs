//! Reading with a limit on the whole, not only on each read: a peer that sends a byte
//! now and then cannot keep a connection for ever.

use std::io::{self, Read};
use std::net::TcpStream;
use std::time::{Duration, Instant};

pub struct Deadline<'a> {
    stream: &'a TcpStream,
    idle: Duration,
    until: Instant,
}

impl<'a> Deadline<'a> {
    /// No single read waits longer than `idle`, and all of them end after `whole`.
    pub fn new(stream: &'a TcpStream, idle: Duration, whole: Duration) -> Self {
        Self {
            stream,
            idle,
            until: Instant::now() + whole,
        }
    }

    /// A new limit on the whole, counted from now.
    pub fn allow(&mut self, whole: Duration) {
        self.until = Instant::now() + whole;
    }
}

impl Read for Deadline<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left.min(self.idle)))?;
        self.stream.read(buffer)
    }
}
