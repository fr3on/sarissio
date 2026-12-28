//! Accepting connections: one thread each. Those over the limit wait their turn.

use std::collections::HashMap;
use std::net::{IpAddr, Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use sarissio_common::history;
use sarissio_common::json::Json;
use sarissio_common::tls::{Accepted, Certificates, Conn};

use crate::config::Limits;
use crate::{http, lock, sampler, Gateway};

/// Places in the line for each place being served.
const LINE: usize = 3;
/// Clients over HTTPS being told there is no room, at once. Past this they are just closed.
const REFUSALS: usize = 1024;

/// How many are served and how many wait, in all and from each address.
#[derive(Default)]
struct Counts {
    running: usize,
    waiting: usize,
    by: HashMap<IpAddr, (usize, usize)>,
}

struct Door {
    limits: Limits,
    counts: Mutex<Counts>,
    left: Condvar,
}

impl Door {
    /// One address cannot take more than half of what is served or of the line. This machine
    /// is exempt: a proxy in front of the gateway and the helper's own checks come from here.
    fn share(&self, from: IpAddr, of: usize) -> usize {
        if from.is_loopback() {
            of
        } else {
            of.div_ceil(2)
        }
    }

    /// Take a place in the line, if there is one.
    fn join(&self, from: IpAddr) -> bool {
        let mut counts = lock(&self.counts);
        // Those who can be served at once need no room in the line.
        let room = self.limits.connections * (LINE + 1);
        let (running, waiting) = counts.by.get(&from).copied().unwrap_or_default();
        let own = self.share(from, room);
        if counts.running + counts.waiting >= room || running + waiting >= own {
            return false;
        }
        counts.waiting += 1;
        counts.by.entry(from).or_default().1 += 1;
        true
    }

    /// Leave the line without having been served.
    fn leave(&self, from: IpAddr) {
        let mut counts = lock(&self.counts);
        counts.waiting -= 1;
        if let Some(own) = counts.by.get_mut(&from) {
            own.1 -= 1;
            if *own == (0, 0) {
                counts.by.remove(&from);
            }
        }
    }

    /// Wait for a place to be served in. `false`, and out of the line, if none came in time.
    fn enter(&self, from: IpAddr) -> bool {
        let most = self.limits.connections;
        let full = |counts: &mut Counts| {
            counts.running >= most || counts.by.get(&from).is_some_and(|c| c.0 >= self.share(from, most))
        };
        let (mut counts, wait) = self
            .left
            .wait_timeout_while(lock(&self.counts), self.limits.wait, full)
            .unwrap_or_else(|e| e.into_inner());
        let late = wait.timed_out() && full(&mut counts);
        counts.waiting -= 1;
        let own = counts.by.entry(from).or_default();
        own.1 -= 1;
        if !late {
            own.0 += 1;
            counts.running += 1;
        }
        !late
    }
}

/// A place being served in, for as long as it lives.
struct Slot(Arc<Door>, IpAddr);

impl Drop for Slot {
    fn drop(&mut self) {
        let mut counts = lock(&self.0.counts);
        counts.running -= 1;
        if let Some(own) = counts.by.get_mut(&self.1) {
            own.0 -= 1;
            if *own == (0, 0) {
                counts.by.remove(&self.1);
            }
        }
        // Not just one: the next in line may be held back by its own address's share.
        self.0.left.notify_all();
    }
}

fn turn_away(client: &Conn) {
    http::respond(
        client,
        "503 Service Unavailable",
        "Content-Type: application/json\r\nRetry-After: 5\r\n",
        r#"{"error":{"message":"sarissio: too many requests"}}"#,
    );
    http::linger(client);
}

/// Tell a client there is no room, once it has said what it wants.
fn say_full(client: &Conn) {
    // Reading first completes a TLS handshake, or the answer never leaves.
    let _ = client.tcp().set_read_timeout(Some(Duration::from_secs(5)));
    let _ = http::read_head(client);
    turn_away(client);
    if client.secure() {
        client.shutdown(Shutdown::Write);
    }
}

fn refuse_turn(client: TcpStream, certificates: &Certificates) {
    if let Ok(Accepted::Ready(client)) = Conn::accept(client, certificates) {
        say_full(&client);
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
        let door = Arc::new(Door {
            limits: self.config.limits,
            counts: Mutex::default(),
            left: Condvar::new(),
        });
        let certificates = Arc::new(Certificates::new(self.config.tls.clone()));
        let refusing = Arc::new(());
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
            // This machine asking by its own network address is this machine all the same:
            // the app checks on the gateway that way when it listens there.
            let own = client.local_addr().is_ok_and(|a| a.ip() == from);
            let from = if own { IpAddr::from([127, 0, 0, 1]) } else { from };
            if !door.join(from) {
                // Over TLS an answer needs a handshake, which must not hold up this loop.
                if certificates.current().is_none() {
                    turn_away(&Conn::plain(client));
                } else if Arc::strong_count(&refusing) <= REFUSALS {
                    let (place, certificates) = (Arc::clone(&refusing), Arc::clone(&certificates));
                    let _ = thread::Builder::new().spawn(move || {
                        let _place = place;
                        refuse_turn(client, &certificates);
                    });
                }
                continue;
            }
            let (door, gateway) = (Arc::clone(&door), Arc::clone(&self));
            let certificates = Arc::clone(&certificates);
            // The thread takes `door` with it; this one gives the place back if none starts.
            let line = Arc::clone(&door);
            let started = thread::Builder::new().spawn(move || {
                let client = match Conn::accept(client, &certificates) {
                    Ok(Accepted::Ready(client)) => client,
                    Ok(Accepted::Refused(client)) => {
                        door.leave(from);
                        http::respond_error(&client, "403 Forbidden", "use https:// for this server");
                        return http::linger(&client);
                    }
                    Err(_) => return door.leave(from),
                };
                match gateway.hear(&client) {
                    Ok(head) if door.enter(from) => {
                        let _slot = Slot(door, from);
                        gateway.handle(&client, head);
                    }
                    Ok(_) => turn_away(&client),
                    Err(e) => {
                        door.leave(from);
                        crate::refuse(&client, &e);
                    }
                }
                // Over TLS an end that was not announced looks like a cut to the client.
                if client.secure() {
                    client.shutdown(Shutdown::Write);
                }
            });
            if let Err(e) = started {
                line.leave(from);
                eprintln!("cannot start a thread: {e}");
            }
        }
    }
}
