//! Accepting connections: one thread each, up to the limit.

use std::net::TcpListener;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use sarissio_common::history;
use sarissio_common::json::Json;

use crate::{http, sampler, Gateway};

/// Counts a connection for as long as it lives.
struct Slot(Arc<Gateway>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Gateway {
    /// Accept connections forever.
    pub fn serve(self: Arc<Self>, listener: TcpListener) {
        if let Some(folder) = self.config.history.clone() {
            history::add(
                &folder,
                "events",
                vec![("what", Json::String("gateway started".into()))],
            );
            let upstream = self.config.upstream.clone();
            thread::spawn(move || sampler::sample(&folder, &upstream));
        }
        for client in listener.incoming() {
            let client = match client {
                Ok(client) => client,
                Err(e) => {
                    // Usually out of file handles; do not spin on it.
                    eprintln!("accept: {e}");
                    thread::sleep(Duration::from_millis(200));
                    continue;
                }
            };
            let full = self.active.fetch_add(1, Ordering::SeqCst) >= self.config.limits.connections;
            let slot = Slot(Arc::clone(&self));
            if full {
                http::respond_error(&client, "503 Service Unavailable", "too many requests");
                http::linger(&client);
                continue;
            }
            if let Err(e) = thread::Builder::new().spawn(move || slot.0.handle(&client)) {
                eprintln!("cannot start a thread: {e}");
            }
        }
    }
}
