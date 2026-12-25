//! The server's own certificate for HTTPS, made with the `openssl` tool.
//!
//! An authority is made once and kept, so a computer told to trust it keeps trusting the
//! server when the certificate is made again. HTTPS is on while `cert.pem` is there.

use std::fs;
use std::net::{IpAddr, SocketAddr};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::paths::Paths;
use crate::Result;

/// Apple's systems refuse a server certificate that lasts longer than 825 days.
const DAYS: &str = "820";

pub fn folder(paths: &Paths) -> PathBuf {
    paths.env.with_file_name("tls")
}

pub fn on(paths: &Paths) -> bool {
    folder(paths).join("cert.pem").exists()
}

pub fn remove(paths: &Paths) -> Result<()> {
    for name in ["cert.pem", "key.pem"] {
        match fs::remove_file(folder(paths).join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("certificate: {e}")),
            _ => {}
        }
    }
    Ok(())
}

fn openssl(folder: &Path, args: &[&str]) -> Result<()> {
    let out = Command::new("openssl")
        .current_dir(folder)
        .args([
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-nodes",
        ])
        .args(args)
        .output()
        .map_err(|e| format!("certificate: the openssl program is needed: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(format!(
        "certificate: {}",
        why.lines().last().unwrap_or("openssl failed")
    ))
}

fn private(path: &Path, mode: u32) -> Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(|e| format!("certificate: {e}"))
}

/// The names and addresses the server is reached by.
fn names(host: &str, addresses: &[&str]) -> String {
    let mut all = vec!["DNS:localhost".to_owned(), "IP:127.0.0.1".to_owned()];
    let short = host.split('.').next().unwrap_or_default();
    let local = format!("{short}.local");
    for text in [host, short, &local].into_iter().chain(addresses.iter().copied()) {
        let bare = match text.parse::<SocketAddr>() {
            Ok(address) => address.ip().to_string(),
            Err(_) => text.rsplit_once(':').map_or(text, |f| f.0).to_owned(),
        };
        let plain = !bare.is_empty() && bare.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.:".contains(&b));
        if !plain || bare.starts_with('.') {
            continue;
        }
        let entry = match bare.parse::<IpAddr>() {
            Ok(ip) => format!("IP:{ip}"),
            Err(_) => format!("DNS:{bare}"),
        };
        if !all.contains(&entry) {
            all.push(entry);
        }
    }
    all.join(",")
}

pub fn make(paths: &Paths, listen: &str) -> Result<()> {
    let folder = folder(paths);
    fs::create_dir_all(&folder).map_err(|e| format!("certificate: {e}"))?;
    private(&folder, 0o700)?;
    let host = fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    let host = host.trim();
    let web = fs::read_to_string(paths.env.with_file_name("sarissio-web.env")).unwrap_or_default();
    let mut addresses = vec![listen];
    addresses.extend(web.lines().filter_map(|l| l.split_once('=')).map(|f| f.1.trim()));

    if !folder.join("ca.pem").exists() || !folder.join("ca.key").exists() {
        let subject = format!("/CN=Sarissio {}", if host.is_empty() { "server" } else { host });
        openssl(
            &folder,
            &[
                "-keyout",
                "ca.key",
                "-out",
                "ca.pem",
                "-days",
                "3650",
                "-subj",
                &subject,
                "-addext",
                "basicConstraints=critical,CA:TRUE,pathlen:0",
                "-addext",
                "keyUsage=critical,keyCertSign",
            ],
        )?;
        private(&folder.join("ca.key"), 0o600)?;
    }
    let alternatives = format!("subjectAltName={}", names(host, &addresses));
    openssl(
        &folder,
        &[
            "-CA",
            "ca.pem",
            "-CAkey",
            "ca.key",
            "-keyout",
            "key.new",
            "-out",
            "cert.new",
            "-days",
            DAYS,
            "-subj",
            "/CN=Sarissio server",
            "-addext",
            &alternatives,
            "-addext",
            "basicConstraints=critical,CA:FALSE",
            "-addext",
            "extendedKeyUsage=serverAuth",
        ],
    )?;
    private(&folder.join("key.new"), 0o600)?;
    // The certificate last: its arrival is what tells the servers to read both.
    for (from, to) in [("key.new", "key.pem"), ("cert.new", "cert.pem")] {
        fs::rename(folder.join(from), folder.join(to)).map_err(|e| format!("certificate: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sarissio_common::tls::{self, rustls, Accepted, Certificates, Conn};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::Arc;

    #[test]
    fn a_client_that_trusts_the_authority_is_answered() {
        let root = std::env::temp_dir().join(format!("tls-test-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let mut paths = Paths::new();
        paths.env = root.join("sarissio-gateway.env");
        make(&paths, "127.0.0.1:25601").unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let certificates = Certificates::new(Some(folder(&paths)));
        let server = std::thread::spawn(move || {
            // Twice over TLS, then once plain from this machine.
            for _ in 0..3 {
                let (tcp, _) = listener.accept().unwrap();
                let Ok(Accepted::Ready(conn)) = Conn::accept(tcp, &certificates) else {
                    panic!("refused");
                };
                let mut got = vec![0; 200_000];
                (&conn).read_exact(&mut got).unwrap();
                (&conn).write_all(&got).unwrap();
                conn.shutdown(std::net::Shutdown::Write);
            }
        });
        let mut roots = rustls::RootCertStore::empty();
        for cert in tls::certificates(&folder(&paths).join("ca.pem")).unwrap() {
            roots.add(cert).unwrap();
        }
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = Arc::new(
            rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(roots)
                .with_no_client_auth(),
        );
        let sent: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
        for name in ["localhost", "127.0.0.1"] {
            let client = rustls::ClientConnection::new(config.clone(), name.to_owned().try_into().unwrap()).unwrap();
            let mut stream = rustls::StreamOwned::new(client, TcpStream::connect(address).unwrap());
            stream.write_all(&sent).unwrap();
            let mut back = Vec::new();
            stream.read_to_end(&mut back).unwrap();
            assert!(back == sent);
        }
        let mut plain = TcpStream::connect(address).unwrap();
        plain.write_all(&sent).unwrap();
        let mut back = Vec::new();
        plain.read_to_end(&mut back).unwrap();
        assert!(back == sent);
        server.join().unwrap();

        remove(&paths).unwrap();
        assert!(!on(&paths));
        assert!(folder(&paths).join("ca.pem").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
