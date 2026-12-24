//! What `sarissio sync` shows: a short header, then one line that is rewritten in place.
//! When the output is not a terminal (a log, a pipe) only what happens is written, with its time.

use std::io::{IsTerminal, Write};
use std::time::{Duration, Instant};

use crate::jv::{self, Json};

const BAR: usize = 20;
/// A first run shows how far it is from this many chats on.
const LONG: usize = 50;

pub struct Screen {
    live: bool,
    /// One JSON object a line, for the menu bar app.
    json: bool,
    /// Chats sent since the program started.
    total: usize,
    last: Option<(usize, String)>,
    lost: Option<Instant>,
}

/// The server's words go to the terminal: nothing in them may steer it.
fn clean(text: &str) -> String {
    text.replace(char::is_control, " ")
}

fn clock() -> String {
    let out = std::process::Command::new("date").arg("+%H:%M").output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

pub fn chats(n: usize) -> String {
    format!("{n} chat{}", if n == 1 { "" } else { "s" })
}

pub fn lasted(time: Duration) -> String {
    match time.as_secs() {
        s if s < 60 => format!("{s} s"),
        s if s < 3600 => format!("{} min", s / 60),
        s => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}

impl Screen {
    pub fn new(json: bool) -> Self {
        Self {
            live: !json && std::io::stdout().is_terminal(),
            json,
            total: 0,
            last: None,
            lost: None,
        }
    }

    fn emit(&self, event: &str, fields: Vec<(&str, Json)>) {
        let mut all = vec![("event".to_owned(), jv::s(event))];
        all.extend(fields.into_iter().map(|(k, v)| (k.to_owned(), v)));
        println!("{}", jv::out(&Json::Object(all)));
    }

    fn paint(&self, code: &str, text: &str) -> String {
        if self.live && std::env::var_os("NO_COLOR").is_none() {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    /// The line at the bottom, replaced by the next one. A log has no use for it.
    fn status(&self, line: &str) {
        if self.live {
            print!("\r\x1b[2K{line}");
            let _ = std::io::stdout().flush();
        }
    }

    /// Something that happened: it stays, above the status line.
    fn event(&self, mark: &str, text: &str) {
        let clear = if self.live { "\r\x1b[2K" } else { "" };
        println!("{clear}{}  {mark} {text}", self.paint("2", &clock()));
    }

    pub fn header(&self, server: &str, interval: i64) {
        if self.json {
            return self.emit("connected", vec![("interval", jv::n(interval))]);
        }
        let every = match interval {
            0 => "only when you press Sync now".to_owned(),
            s => format!("every {}", lasted(Duration::from_secs(s.unsigned_abs()))),
        };
        println!(
            "{}  {}",
            self.paint("1", "Sarissio sync"),
            self.paint("2", env!("CARGO_PKG_VERSION"))
        );
        println!("Server   {server}  {}", self.paint("32", "connected"));
        println!("Sends    {every} (change it in the studio)");
        if self.live {
            println!("{}\n", self.paint("2", "Ctrl+C to stop"));
        }
    }

    pub fn progress(&self, sent: usize, total: usize, since: Instant) {
        if total < LONG || sent == 0 {
            return;
        }
        if self.json {
            return self.emit("progress", vec![("sent", jv::n(sent)), ("total", jv::n(total))]);
        }
        let filled = BAR * sent / total;
        let left = since.elapsed().as_secs_f64() * (total - sent) as f64 / sent as f64;
        let bar = "█".repeat(filled) + &"░".repeat(BAR - filled);
        let text = format!("Sending {}  {bar}  {}%", chats(total), 100 * sent / total);
        match left as u64 {
            0 => self.status(&text),
            s => self.status(&format!("{text}  about {}", lasted(Duration::from_secs(s)))),
        }
    }

    /// A round finished: `sent` chats went, from `projects` switched-on projects.
    pub fn sent(&mut self, sent: usize, projects: usize) {
        if self.json {
            return self.emit("sent", vec![("sent", jv::n(sent)), ("projects", jv::n(projects))]);
        }
        if sent > 0 {
            self.total += sent;
            self.last = Some((sent, clock()));
            let from = format!("{projects} project{}", if projects == 1 { "" } else { "s" });
            // A terminal shows small rounds in the status line only; a log keeps them all.
            if !self.live || sent >= LONG {
                self.event(&self.paint("32", "✓"), &format!("Sent {} from {from}", chats(sent)));
            }
        }
        self.idle(projects);
    }

    fn idle(&self, projects: usize) {
        let text = if projects == 0 {
            "No project is switched on yet: choose them in the studio".to_owned()
        } else {
            match &self.last {
                Some((n, at)) => format!("Up to date · sent {} at {at} · {} so far", chats(*n), self.total),
                None => format!("Up to date · {projects} projects, nothing new"),
            }
        };
        self.status(&format!("{} {text}", self.paint("32", "✓")));
    }

    /// Said once when it starts to fail; after that only the status line counts the time.
    pub fn failed(&mut self, error: &str) {
        let error = clean(error);
        if self.json {
            self.lost.get_or_insert_with(Instant::now);
            return self.emit("failed", vec![("message", jv::s(error))]);
        }
        match self.lost {
            None => {
                self.lost = Some(Instant::now());
                self.event(&self.paint("33", "!"), &format!("{error}. Trying again."));
            }
            Some(since) => self.status(&format!(
                "{} Still not working, {} so far",
                self.paint("33", "!"),
                lasted(since.elapsed())
            )),
        }
    }

    pub fn worked(&mut self, projects: usize) {
        if let Some(since) = self.lost.take() {
            if self.json {
                return self.emit("back", Vec::new());
            }
            self.event(
                &self.paint("32", "✓"),
                &format!("Back after {}", lasted(since.elapsed())),
            );
            self.idle(projects);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_counts_read_naturally() {
        assert_eq!(chats(1), "1 chat");
        assert_eq!(chats(107), "107 chats");
        assert_eq!(lasted(Duration::from_secs(45)), "45 s");
        assert_eq!(lasted(Duration::from_secs(900)), "15 min");
        assert_eq!(lasted(Duration::from_secs(3900)), "1 h 5 min");
        assert_eq!(clean("a\x1b[2Jb"), "a [2Jb");
    }
}
