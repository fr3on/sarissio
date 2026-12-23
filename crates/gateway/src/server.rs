//! Accepting connections: one thread each, up to the limit.

use std::collections::HashMap;
use std::net::{IpAddr, TcpListener};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use sarissio_common::history;
use sarissio_common::json::Json;

use crate::{http, sampler, Gateway};

/// Counts a connection for as long as it lives.
struct Slot(Arc<Gateway>, Arc<Mutex<HashMap<IpAddr, usize>>>, IpAddr);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
        if let Some(n) = self.1.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&self.2) {
            *n -= 1;
        }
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
        let open: Arc<Mutex<HashMap<IpAddr, usize>>> = Arc::default();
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
            let Ok(from) = client.peer_addr().map(|a| a.ip()) else {
                continue;
            };
            // One address cannot take more than half. This machine is exempt: a proxy in
            // front of the gateway and the helper's own checks come from here.
            let limit = self.config.limits.connections;
            let taken = {
                let mut open = open.lock().unwrap_or_else(|e| e.into_inner());
                let count = open.entry(from).or_default();
                *count += 1;
                !from.is_loopback() && *count > limit.div_ceil(2)
            };
            let full = self.active.fetch_add(1, Ordering::SeqCst) >= limit || taken;
            let slot = Slot(Arc::clone(&self), Arc::clone(&open), from);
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
