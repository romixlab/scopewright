//! The host's side: a program started over its standard input and output.

use crate::end::{Death, End, death};
use crate::group::Group;
use std::collections::VecDeque;
use std::io::{self, Read as _};
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use ww_si::{Bytes, Millis};

/// The last bytes of a program's standard error that are kept: enough for why it ended.
const SAID_MAX: usize = 4_096;

/// Longest a program may take to end once it closed its output.
const GONE_MAX: Millis<u32> = Millis::new(2_000);
/// How often it is looked at meanwhile.
const LOOK_EVERY: Millis<u32> = Millis::new(1);
/// Longest wait for the end of its standard error once it is gone. That closes with the program and those it started,
/// unless one of them left its group.
const LAST_WORDS_MAX: Millis<u32> = Millis::new(500);

/// The end of what a program wrote to its standard error.
type Said = Arc<Mutex<VecDeque<u8>>>;

/// A program that runs. Dropping it ends the program and all it started.
#[derive(Debug)]
pub struct Running {
    child: Child,
    group: Arc<Group>,
    said: Said,
    /// Told once its standard error closed.
    said_all: Receiver<()>,
    /// Its thread ends when this closes.
    _held: Sender<()>,
    #[cfg(target_os = "macos")]
    watched: Watched,
}

/// The look at its size (macOS).
#[cfg(target_os = "macos")]
#[derive(Debug)]
struct Watched {
    /// Whether it was ended for its size.
    is_full: Arc<std::sync::atomic::AtomicBool>,
    /// The look ends when this closes.
    _held: Sender<()>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.group.end(&mut self.child).ok();
    }
}

/// Starts `program` with `args` and an empty environment. On Unix nothing else this process has open passes to it.
///
/// It gets at most `memory` where the host holds the limit (Windows and macOS); on Linux the program limits itself ([crate::Confined::limit_memory]). One argument more, the last, is the
/// number of this process, for [crate::confine].
///
/// # Errors
///
/// The system's error when it does not start.
pub fn start(program: &Path, args: &[&str], memory: Bytes<u64>) -> io::Result<(Running, ChildStdin, ChildStdout)> {
    let mut command = Command::new(program);
    command.args(args).arg(std::process::id().to_string()).env_clear();
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let said = Said::default();
    let (tell, told) = sync_channel(1);
    let (closed, said_all) = sync_channel(1);
    let (held, let_go) = channel();
    let keeper = Keeper { tell, said: Arc::clone(&said), closed, let_go };
    let thread = std::thread::Builder::new().name("process".to_owned());
    thread.spawn(move || keeper.keep(command, memory))?;
    let gone = |_| io::Error::other("the thread that starts the program is gone");
    let (child, group) = told.recv().map_err(gone)??;
    let group = Arc::new(group);
    #[cfg(target_os = "macos")]
    let watched = watched(&group, memory);
    let mut running = Running {
        child,
        group,
        said,
        said_all,
        _held: held,
        #[cfg(target_os = "macos")]
        watched: watched?,
    };
    match (running.child.stdin.take(), running.child.stdout.take()) {
        (Some(input), Some(output)) => Ok((running, input, output)),
        _ => Err(io::Error::other("the program has no input or output")),
    }
}

#[cfg(target_os = "macos")]
fn watched(group: &Arc<Group>, max: Bytes<u64>) -> io::Result<Watched> {
    let is_full = Arc::default();
    let (held, over) = channel();
    let (watched, told) = (Arc::clone(group), Arc::clone(&is_full));
    let thread = std::thread::Builder::new().name("process-size".to_owned());
    thread.spawn(move || crate::watch::watch(&watched, max, &told, &over))?;
    Ok(Watched { is_full, _held: held })
}

/// The thread of a program. It starts the program, reads its standard error, and stays until the program is let go: a
/// program that confined itself ends with the thread that started it.
struct Keeper {
    tell: SyncSender<io::Result<(Child, Group)>>,
    said: Said,
    closed: SyncSender<()>,
    let_go: Receiver<()>,
}

impl Keeper {
    fn keep(self, mut command: Command, memory: Bytes<u64>) {
        let started = spawn(&mut command, memory).map(|(mut child, group)| (child.stderr.take(), (child, group)));
        let errors = match started {
            Ok((errors, started)) => {
                self.tell.send(Ok(started)).ok();
                errors
            }
            Err(error) => {
                self.tell.send(Err(error)).ok();
                return;
            }
        };
        if let Some(errors) = errors {
            keep_last(errors, &self.said);
        }
        self.closed.send(()).ok();
        // nothing is ever said: it closes
        self.let_go.recv().ok();
    }
}

#[cfg(windows)]
fn spawn(command: &mut Command, memory: Bytes<u64>) -> io::Result<(Child, Group)> {
    use std::os::windows::process::CommandExt as _;
    /// `CREATE_NO_WINDOW`: no console window opens for the program.
    const NO_WINDOW: u32 = 0x0800_0000;
    // Windows programs look their system folder up in the environment
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    command.creation_flags(NO_WINDOW);
    let (child, job) = job_limits::Limits::new().process_memory(memory.get()).spawn(command)?;
    Ok((child, Group::of(job)))
}

#[cfg(not(windows))]
fn spawn(command: &mut Command, _memory: Bytes<u64>) -> io::Result<(Child, Group)> {
    crate::group::apart(command);
    crate::inherited::close_for_programs();
    let child = command.spawn()?;
    let group = Group::of(&child);
    Ok((child, group))
}

impl Running {
    /// Ends the program now, unless it has ended, and says why it is gone. A program this call ends counts as
    /// [Death::Killed].
    pub fn end(mut self) -> End {
        self.over()
    }

    /// Waits for a program that is ending: call it once its output has closed. One that closed its output and goes on
    /// is ended after `GONE_MAX`, and with it all it started.
    pub fn gone(mut self) -> End {
        let deadline = Instant::now() + Duration::from(GONE_MAX);
        while !self.group.has_ended(&mut self.child) && Instant::now() < deadline {
            std::thread::sleep(Duration::from(LOOK_EVERY));
        }
        self.over()
    }

    /// Ends what is left of it and says why it is gone.
    fn over(&mut self) -> End {
        let status = self.group.end(&mut self.child);
        // whoever still holds its standard error does not hold this
        self.said_all.recv_timeout(Duration::from(LAST_WORDS_MAX)).ok();
        #[cfg(target_os = "macos")]
        if self.watched.is_full.load(std::sync::atomic::Ordering::Acquire) {
            return End { death: Death::Memory };
        }
        let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        let said = String::from_utf8_lossy(said.make_contiguous());
        let death = match status {
            Ok(status) => death(status, &said),
            Err(error) => Death::Killed(error.to_string()),
        };
        End { death }
    }
}

/// Keeps the last [SAID_MAX] bytes of `errors` in `said`, read to its end so that the program never waits on it.
fn keep_last(mut errors: ChildStderr, said: &Said) {
    let mut chunk = [0; 1_024];
    loop {
        match errors.read(&mut chunk) {
            Ok(0) => break,
            Ok(len) => {
                let mut last = said.lock().unwrap_or_else(PoisonError::into_inner);
                last.extend(chunk.iter().take(len));
                let old = last.len().saturating_sub(SAID_MAX);
                last.drain(..old);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
}
