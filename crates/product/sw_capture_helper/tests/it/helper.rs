//! The program under test, and what it writes, read back.

use rustix::process::{Pid, Signal, kill_process};
use std::io::Read as _;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use sw_pcap::{Reader, Step};

/// A packet of the capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Read {
    pub(crate) data: Vec<u8>,
    pub(crate) length: u32,
    /// Its time in nanoseconds since 1970.
    pub(crate) at: i64,
    pub(crate) lost: u64,
}

/// A capture that runs.
pub(crate) struct Helper {
    pub(crate) child: Child,
    pub(crate) stdin: Option<ChildStdin>,
    pub(crate) stdout: ChildStdout,
    stderr: ChildStderr,
    pub(crate) reader: Reader,
    /// A packet that came together with the interfaces: the system may send one of its own at any time.
    first: Option<Read>,
}

/// A capture that was stopped.
pub(crate) struct Stopped {
    /// The packets that were left to read.
    pub(crate) left: Vec<Read>,
    /// All packets the first source lost.
    pub(crate) lost: u64,
    pub(crate) status: ExitStatus,
    pub(crate) errors: String,
}

/// The program with `args`, as `pkexec` calls it for root.
pub(crate) fn command(args: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_scopewright-capture"));
    command.args(args.split_whitespace()).env_clear().env("PKEXEC_UID", "0");
    command
}

impl Helper {
    /// Starts a capture and waits until its sources are open.
    pub(crate) fn start(args: &str) -> Self {
        let mut command = command(args);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("started");
        let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let mut helper = Self {
            child,
            stdin,
            stdout: stdout.expect("a pipe"),
            stderr: stderr.expect("a pipe"),
            reader: Reader::default(),
            first: None,
        };
        while helper.reader.interfaces().is_empty() {
            if !helper.feed() {
                let (status, errors) = helper.ended();
                panic!("no capture, {status}: {errors}");
            }
            helper.first = helper.next();
        }
        helper
    }

    /// Halts the program, so that it reads nothing until [`Self::go_on`].
    pub(crate) fn halt(&self) {
        let id = Pid::from_child(&self.child);
        kill_process(id, Signal::STOP).expect("halted");
        // the state stands behind the name, which is in parentheses
        let is_halted = |stat: String| stat.rsplit_once(") ").is_some_and(|(_, rest)| rest.starts_with('T'));
        while !std::fs::read_to_string(format!("/proc/{id}/stat")).is_ok_and(is_halted) {
            std::thread::yield_now();
        }
    }

    /// Lets the program go on after [`Self::halt`].
    pub(crate) fn go_on(&self) {
        kill_process(Pid::from_child(&self.child), Signal::CONT).expect("it goes on");
    }

    /// Reads more of the capture. False at its end.
    fn feed(&mut self) -> bool {
        let mut part = vec![0; 1 << 16];
        let len = self.stdout.read(&mut part).expect("read");
        self.reader.feed(part.get(..len).expect("no more than there is room"));
        len > 0
    }

    /// The next packet of what was read.
    fn next(&mut self) -> Option<Read> {
        if let Some(first) = self.first.take() {
            return Some(first);
        }
        match self.reader.step().expect("a capture") {
            Step::Packet(packet) => Some(Read {
                data: packet.data.to_vec(),
                length: packet.length.get(),
                at: packet.time.expect("a time").get(),
                lost: packet.lost.map_or(0, |lost| lost.get()),
            }),
            Step::Hungry | Step::End => None,
        }
    }

    /// The packets up to the first that `is_last`, or to the capture's end.
    pub(crate) fn read_to(&mut self, is_last: impl Fn(&Read) -> bool) -> Vec<Read> {
        let mut read = Vec::new();
        loop {
            while let Some(packet) = self.next() {
                read.push(packet);
                if read.last().is_some_and(&is_last) {
                    return read;
                }
            }
            if !self.feed() {
                return read;
            }
        }
    }

    /// Stops the capture and gives what was left.
    pub(crate) fn stop(mut self) -> Stopped {
        drop(self.stdin.take());
        let left = self.read_to(|_| false);
        let (status, errors) = self.ended();
        let lost = self.reader.interfaces().first().expect("a source").lost.get();
        Stopped { left, lost, status, errors }
    }

    /// How the program ended, and what it said.
    pub(crate) fn ended(&mut self) -> (ExitStatus, String) {
        let mut errors = String::new();
        self.stderr.read_to_string(&mut errors).expect("read");
        (self.child.wait().expect("ended"), errors)
    }
}
