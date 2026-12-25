//! A client connection that is either plain or TLS on the same port.
//!
//! HTTPS is on while the certificate folder holds `cert.pem` and `key.pem`, so turning it on
//! or renewing it needs no restart. This machine may still speak plain HTTP then: the app's own
//! helpers do.

use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

pub use rustls;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, RootCertStore, ServerConfig, ServerConnection};

use crate::deadline::{Deadline, Source};

/// The first byte of a TLS handshake. No HTTP method starts with it.
const HANDSHAKE: u8 = 0x16;
const FIRST_BYTE: Duration = Duration::from_secs(30);

/// Whether a connection from `peer` to `own` comes from this machine.
fn this_machine(peer: IpAddr, own: IpAddr) -> bool {
    peer.is_loopback() || peer == own
}

pub fn folder() -> PathBuf {
    if let Some(folder) = std::env::var_os("SARISSIO_TLS_DIR") {
        return folder.into();
    }
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/sarissio/tls")
}

pub fn certificates(file: &Path) -> io::Result<Vec<CertificateDer<'static>>> {
    CertificateDer::pem_file_iter(file)
        .and_then(Iterator::collect)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("certificate: {e}")))
}

pub fn config(folder: &Path) -> io::Result<Arc<ServerConfig>> {
    let bad = |e: &dyn std::fmt::Display| io::Error::new(io::ErrorKind::InvalidData, format!("certificate: {e}"));
    let certs = certificates(&folder.join("cert.pem"))?;
    let key = PrivateKeyDer::from_pem_file(folder.join("key.pem")).map_err(|e| bad(&e))?;
    // Deprecated for lacking post-quantum key exchange; the other provider is a bigger build.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| bad(&e))?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| bad(&e))?;
    Ok(Arc::new(config))
}

/// For a program that connects to a server: it trusts the authority in `file` and no other.
pub fn client(file: &Path) -> io::Result<Arc<ClientConfig>> {
    let bad = |e: &dyn std::fmt::Display| io::Error::new(io::ErrorKind::InvalidData, format!("certificate: {e}"));
    let mut roots = RootCertStore::empty();
    for certificate in certificates(file)? {
        roots.add(certificate).map_err(|e| bad(&e))?;
    }
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| bad(&e))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

type Loaded = (SystemTime, Option<Arc<ServerConfig>>);

/// The certificate in a folder, read again when the file changes.
pub struct Certificates {
    folder: Option<PathBuf>,
    loaded: Mutex<Option<Loaded>>,
}

impl Certificates {
    /// Without a folder there is never HTTPS.
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder,
            loaded: Mutex::default(),
        }
    }

    /// `None` when HTTPS is off. A certificate that cannot be read is `Some(None)`: HTTPS was
    /// asked for, so nothing falls back to plain.
    pub fn current(&self) -> Option<Option<Arc<ServerConfig>>> {
        let changed = std::fs::metadata(self.folder.as_ref()?.join("cert.pem"))
            .and_then(|m| m.modified())
            .ok()?;
        let mut loaded = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        if loaded.as_ref().is_none_or(|l| l.0 != changed || l.1.is_none()) {
            let config = config(self.folder.as_ref()?).map_err(|e| eprintln!("{e}")).ok();
            *loaded = Some((changed, config));
        }
        loaded.as_ref().map(|l| l.1.clone())
    }
}

pub struct Conn {
    tcp: TcpStream,
    tls: Option<RefCell<ServerConnection>>,
}

/// What became of a new connection.
pub enum Accepted {
    Ready(Conn),
    /// Plain HTTP from elsewhere while HTTPS is on.
    Refused(Conn),
}

impl Conn {
    pub fn plain(tcp: TcpStream) -> Self {
        Self { tcp, tls: None }
    }

    /// Call from the connection's own thread: it waits for the client's first byte.
    pub fn accept(tcp: TcpStream, certificates: &Certificates) -> io::Result<Accepted> {
        let Some(config) = certificates.current() else {
            return Ok(Accepted::Ready(Self::plain(tcp)));
        };
        tcp.set_read_timeout(Some(FIRST_BYTE))?;
        tcp.set_write_timeout(Some(FIRST_BYTE))?;
        let mut first = [0u8];
        if tcp.peek(&mut first)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if first[0] != HANDSHAKE {
            let here = this_machine(tcp.peer_addr()?.ip(), tcp.local_addr()?.ip());
            let conn = Self::plain(tcp);
            return Ok(if here {
                Accepted::Ready(conn)
            } else {
                Accepted::Refused(conn)
            });
        }
        let config = config.ok_or_else(|| io::Error::other("the certificate cannot be read"))?;
        let tls = ServerConnection::new(config).map_err(io::Error::other)?;
        Ok(Accepted::Ready(Self {
            tcp,
            tls: Some(RefCell::new(tls)),
        }))
    }

    pub fn secure(&self) -> bool {
        self.tls.is_some()
    }

    /// The socket, for its addresses and time limits. Bytes written to it skip TLS.
    pub fn tcp(&self) -> &TcpStream {
        &self.tcp
    }

    pub fn shutdown(&self, how: Shutdown) {
        if let (Some(tls), Shutdown::Write | Shutdown::Both) = (&self.tls, how) {
            let mut tls = tls.borrow_mut();
            tls.send_close_notify();
            let _ = flush(&mut tls, &self.tcp);
        }
        let _ = self.tcp.shutdown(how);
    }

    /// Read what the client sent, taking bytes off the socket through `raw` so that the
    /// caller's time limit covers the handshake and part records too.
    fn read_with(&self, raw: &mut dyn Read, buffer: &mut [u8]) -> io::Result<usize> {
        let Some(tls) = &self.tls else { return raw.read(buffer) };
        let mut tls = tls.borrow_mut();
        let mut raw = raw;
        loop {
            match tls.reader().read(buffer) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                done => return done,
            }
            flush(&mut tls, &self.tcp)?;
            if tls.read_tls(&mut raw)? == 0 {
                return Ok(0);
            }
            if let Err(e) = tls.process_new_packets() {
                let _ = flush(&mut tls, &self.tcp);
                return Err(io::Error::new(io::ErrorKind::InvalidData, e));
            }
            flush(&mut tls, &self.tcp)?;
        }
    }
}

fn flush(tls: &mut ServerConnection, mut tcp: &TcpStream) -> io::Result<()> {
    while tls.wants_write() {
        tls.write_tls(&mut tcp)?;
    }
    Ok(())
}

impl Read for &Conn {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.read_with(&mut &self.tcp, buffer)
    }
}

impl Write for &Conn {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let Some(tls) = &self.tls else {
            return (&self.tcp).write(data);
        };
        let mut tls = tls.borrow_mut();
        let written = tls.writer().write(data)?;
        flush(&mut tls, &self.tcp)?;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        match &self.tls {
            Some(tls) => flush(&mut tls.borrow_mut(), &self.tcp),
            None => Ok(()),
        }
    }
}

impl Source for Conn {
    fn socket(&self) -> &TcpStream {
        &self.tcp
    }

    fn read_through(&self, raw: &mut Deadline<'_, TcpStream>, buffer: &mut [u8]) -> io::Result<usize> {
        self.read_with(raw, buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_machine_may_stay_plain() {
        let ip = |text: &str| text.parse::<IpAddr>().unwrap();
        assert!(this_machine(ip("127.0.0.1"), ip("127.0.0.1")));
        assert!(this_machine(ip("10.0.0.5"), ip("10.0.0.5")));
        assert!(!this_machine(ip("10.0.0.9"), ip("10.0.0.5")));
    }
}
