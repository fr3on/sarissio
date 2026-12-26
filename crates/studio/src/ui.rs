//! The one look of everything the command line prints.

use std::io::{IsTerminal, Write};

/// Text in a colour, or as it is when the output is not a terminal.
#[derive(Clone, Copy)]
pub struct Paint(bool);

impl Paint {
    pub fn out() -> Paint {
        Paint::on(std::io::stdout().is_terminal())
    }

    pub fn err() -> Paint {
        Paint::on(std::io::stderr().is_terminal())
    }

    fn on(terminal: bool) -> Paint {
        Paint(terminal && std::env::var_os("NO_COLOR").is_none())
    }

    fn with(self, code: &str, text: &str) -> String {
        if self.0 {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    pub fn bold(self, text: &str) -> String {
        self.with("1", text)
    }

    pub fn dim(self, text: &str) -> String {
        self.with("2", text)
    }

    pub fn good(self, text: &str) -> String {
        self.with("32", text)
    }

    pub fn warn(self, text: &str) -> String {
        self.with("33", text)
    }

    pub fn bad(self, text: &str) -> String {
        self.with("31", text)
    }
}

/// A line on the output. A reader that has gone, as with `| head`, is not an error.
pub fn say(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

/// Names in one column, what they are in the next.
pub fn rows<N: AsRef<str>, V: AsRef<str>>(paint: Paint, width: usize, rows: &[(N, V)]) {
    for (name, value) in rows {
        say(&format!(
            "    {}  {}",
            paint.bold(&format!("{:<width$}", name.as_ref())),
            value.as_ref()
        ));
    }
}

/// What went wrong, the first line marked and the rest set under it.
pub fn failure(message: &str) {
    let paint = Paint::err();
    let mut lines = message.lines();
    let first = lines.next().unwrap_or_default();
    // A usage text is help, not a fault.
    if first.starts_with("usage:") {
        eprintln!("\n  {}", message.replace('\n', "\n  "));
    } else {
        eprintln!("\n  {} {first}", paint.bad("✗"));
        for line in lines {
            eprintln!("    {line}");
        }
    }
    eprintln!();
}
