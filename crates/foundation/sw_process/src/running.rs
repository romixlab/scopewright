//! The host's side: a program started over its standard input and output.

use crate::end::{Death, End, death};
use std::collections::VecDeque;
use std::io::{self, Read as _};
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use ww_si::{Bytes, Millis};

/// The last bytes of a program's standard error that are kept: enough for why it ended.
const SAID_MAX: usize = 4_096;

/// Longest a program may take to end once it closed its output.
const GONE_MAX: Millis<u32> = Millis::new(2_000);
/// How often it is looked at meanwhile.
const LOOK_EVERY: Millis<u32> = Millis::new(1);

/// A program that runs. Dropping it ends the program.
#[derive(Debug)]
pub struct Running {
    child: Child,
    /// Gives the end of its standard error once that closes.
    said: Option<JoinHandle<String>>,
    /// The job that holds its memory limit and ends it with this process.
    #[cfg(windows)]
    _job: job_limits::Guard,
}

impl Drop for Running {
    fn drop(&mut self) {
        // a program that ended by itself needs no kill
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

/// Starts `program` with `args`, an empty environment and at most `memory` where the host sets the limit (Windows);
/// elsewhere the program limits itself ([crate::Confined::limit_memory]).
///
/// # Errors
///
/// The system's error when it does not start.
pub fn start(program: &Path, args: &[&str], memory: Bytes<u64>) -> io::Result<(Running, ChildStdin, ChildStdout)> {
    let mut command = Command::new(program);
    command.args(args).env_clear();
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut running = spawn(&mut command, memory)?;
    let streams = (running.child.stdin.take(), running.child.stdout.take(), running.child.stderr.take());
    let (Some(input), Some(output), Some(errors)) = streams else {
        return Err(io::Error::other("the program has no input or output"));
    };
    let reader = std::thread::Builder::new().name("process-errors".to_owned());
    running.said = Some(reader.spawn(move || last_of(errors))?);
    Ok((running, input, output))
}

#[cfg(windows)]
fn spawn(command: &mut Command, memory: Bytes<u64>) -> io::Result<Running> {
    use std::os::windows::process::CommandExt as _;
    /// `CREATE_NO_WINDOW`: no console window opens for the program.
    const NO_WINDOW: u32 = 0x0800_0000;
    // Windows programs look their system folder up in the environment
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    command.creation_flags(NO_WINDOW);
    let (child, job) = job_limits::Limits::new().process_memory(memory.get()).spawn(command)?;
    Ok(Running { child, said: None, _job: job })
}

#[cfg(not(windows))]
fn spawn(command: &mut Command, _memory: Bytes<u64>) -> io::Result<Running> {
    Ok(Running { child: command.spawn()?, said: None })
}

impl Running {
    /// Ends the program now, unless it has ended, and says why it is gone. A program this call ends counts as
    /// [Death::Killed].
    pub fn end(mut self) -> End {
        self.child.kill().ok();
        self.gone()
    }

    /// Waits for a program that is ending: call it once its output has closed. One that closed its output and goes on
    /// is ended after [GONE_MAX].
    pub fn gone(mut self) -> End {
        let deadline = Instant::now() + Duration::from(GONE_MAX);
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from(LOOK_EVERY));
        }
        // one that has ended needs no kill
        self.child.kill().ok();
        let status = self.child.wait();
        let said = self.said.take().and_then(|said| said.join().ok()).unwrap_or_default();
        let death = match status {
            Ok(status) => death(status, &said),
            Err(error) => Death::Killed(error.to_string()),
        };
        End { death }
    }
}

/// The last [SAID_MAX] bytes of `errors`, read to its end so that the program never waits on it.
fn last_of(mut errors: ChildStderr) -> String {
    let mut last = VecDeque::with_capacity(SAID_MAX);
    let mut chunk = [0; 1_024];
    loop {
        match errors.read(&mut chunk) {
            Ok(0) => break,
            Ok(len) => {
                last.extend(chunk.iter().take(len));
                last.drain(..last.len().saturating_sub(SAID_MAX));
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(last.make_contiguous()).into_owned()
}
