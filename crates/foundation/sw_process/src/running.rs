//! The host's side: a program started over its standard input and output.

use crate::end::{Death, End, death};
use crate::group::Group;
use std::collections::VecDeque;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Child, ChildStderr as Errors, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use ww_si::{Bytes, Millis};
#[cfg(windows)]
use {eventfull_module_host::Contained as Child, std::io::PipeReader as Errors};

/// The end of a program's input that the host writes to.
#[cfg(unix)]
pub type Input = std::process::ChildStdin;
/// The end of a program's input that the host writes to.
#[cfg(windows)]
pub type Input = std::io::PipeWriter;
/// The end of a program's output that the host reads.
#[cfg(unix)]
pub type Output = std::process::ChildStdout;
/// The end of a program's output that the host reads.
#[cfg(windows)]
pub type Output = std::io::PipeReader;

/// The app container of the programs started here. There is one for all, so that the rule on their files is written once.
#[cfg(windows)]
const CONTAINER: &str = "scopewright-worker";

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

/// Starts `program` with `args` and an empty environment. Nothing else this process has open passes to it.
///
/// On Windows it runs in an app container without files and network and in its job from its first instruction; where the
/// system refuses either, it does not start. `program` and the libraries beside it are opened to that container for good. All
/// programs started here share it, so they are one to the system: they could reach each other. What it takes to run is there,
/// and of its environment only where the system is and the container's own folders.
///
/// It gets at most `memory` where the host holds the limit (Windows and macOS); on Linux the program limits itself ([crate::Confined::limit_memory]). One argument more, the last, is the
/// number of this process, for [crate::confine].
///
/// # Errors
///
/// The system's error when it does not start.
pub fn start(program: &Path, args: &[&str], memory: Bytes<u64>) -> io::Result<(Running, Input, Output)> {
    let host = std::process::id().to_string();
    let args = args.iter().map(|&arg| arg.to_owned()).chain([host]).collect();
    let order = Order { program: program.to_owned(), args, memory };
    let said = Said::default();
    let (tell, told) = sync_channel(1);
    let (closed, said_all) = sync_channel(1);
    let (held, let_go) = channel();
    let keeper = Keeper { tell, said: Arc::clone(&said), closed, let_go };
    let thread = std::thread::Builder::new().name("process".to_owned());
    thread.spawn(move || keeper.keep(&order))?;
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
    let is_full = Arc::<std::sync::atomic::AtomicBool>::default();
    let (held, over) = channel();
    let (watched, told) = (Arc::clone(group), Arc::clone(&is_full));
    let thread = std::thread::Builder::new().name("process-size".to_owned());
    thread.spawn(move || {
        let runs = || {
            watched
                .leader()
                .filter(|_| !watched.is_over())
                .map(|leader| leader.as_raw_nonzero().get().cast_unsigned())
        };
        if eventfull_module_host::grows_past(max, runs, &over) {
            told.store(true, std::sync::atomic::Ordering::Release);
            watched.kill();
        }
    })?;
    Ok(Watched { is_full, _held: held })
}

/// What to start.
struct Order {
    program: PathBuf,
    args: Vec<String>,
    /// Held by the host on Windows and macOS.
    #[cfg_attr(
        unix,
        expect(dead_code, reason = "Linux limits the program from within, macOS by a look at its size")
    )]
    memory: Bytes<u64>,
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
    fn keep(self, order: &Order) {
        let started = spawn(order).map(|(mut child, group)| (child.stderr.take(), (child, group)));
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

/// Starts the program in the app container and in a job of its own that holds its memory.
#[cfg(windows)]
fn spawn(order: &Order) -> io::Result<(Child, Group)> {
    use eventfull_module_host::{ContainedCommand, Container};
    // every container may go into the system's folder, and the program needs none
    let system = std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("Windows does not say where it is"))?;
    let mut confinement = crate::open::nothing();
    confinement.memory = Some(order.memory);
    confinement.read = with_libraries(&order.program)?;
    let container = Container::lasting(CONTAINER)?;
    let command = ContainedCommand::new(container, &order.program, &confinement, Path::new(&system))?;
    let (child, job) = command.args(&order.args).spawn()?;
    Ok((child, Group::of(job)))
}

/// `program` and the libraries beside it, which the system looks for there first.
#[cfg(windows)]
fn with_libraries(program: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = vec![program.to_owned()];
    let folder = program.parent().ok_or_else(|| io::Error::other("the program has no folder"))?;
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("dll")) {
            files.push(path);
        }
    }
    Ok(files)
}

#[cfg(unix)]
fn spawn(order: &Order) -> io::Result<(Child, Group)> {
    let mut command = Command::new(&order.program);
    command.args(&order.args).env_clear();
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    crate::group::apart(&mut command);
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

    /// Waits for the program for as long as it runs, ends what it started and says why it is gone.
    pub(crate) fn wait(mut self) -> End {
        self.group.wait(&mut self.child);
        self.over()
    }

    /// The program with those it started, for whoever ends them while another thread waits.
    pub(crate) fn group(&self) -> Arc<Group> {
        Arc::clone(&self.group)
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
fn keep_last(mut errors: Errors, said: &Said) {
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
