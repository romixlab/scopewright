//! A virtual X display. Firefox has WebGL only on a display, also when it is headless and shows no window.

use std::io::{BufRead as _, BufReader};
use std::process::{Child, Command, Stdio};

/// An X server that draws into memory, ended when dropped.
pub(crate) struct Display {
    server: Child,
    /// `:<number>`, as the variable `DISPLAY` takes it.
    pub(crate) name: String,
}

impl Display {
    /// Starts `Xvfb` on a free number; `None` when it is not installed or does not start.
    pub(crate) fn start() -> Option<Self> {
        let mut command = Command::new("Xvfb");
        command.args(["-displayfd", "1", "-screen", "0", "1280x800x24", "-nolisten", "tcp"]);
        let mut server = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let told = server.stdout.take();
        let mut display = Self { server, name: String::new() };
        // It writes the number once it takes clients, and closes the pipe when it cannot start.
        let mut number = String::new();
        BufReader::new(told?).read_line(&mut number).ok()?;
        let number: u32 = number.trim().parse().ok()?;
        display.name = format!(":{number}");
        Some(display)
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        // One that ended by itself is what this wants too.
        self.server.kill().ok();
        self.server.wait().ok();
    }
}
