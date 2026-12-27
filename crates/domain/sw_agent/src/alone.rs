//! A program the app asks something without a terminal: the first of a process group of its own, so its end takes along what
//! it started.

use std::path::Path;
use std::process::{Child, Command};

/// Whether the app was started in a terminal.
#[cfg(unix)]
pub(crate) fn is_in_terminal() -> bool {
    std::fs::File::open("/dev/tty").is_ok()
}

/// The command that runs `program` as the first of a process group of its own; when `in_terminal`, in a session of its own,
/// which has no terminal. That takes `setsid`, which comes with Linux.
#[cfg(unix)]
pub(crate) fn command(program: &Path, in_terminal: bool) -> Command {
    use std::os::unix::process::CommandExt as _;
    if in_terminal {
        let mut command = Command::new("setsid");
        command.arg(program);
        command
    } else {
        let mut command = Command::new(program);
        command.process_group(0);
        command
    }
}

/// Kills `child`, which [command] started and nobody waited for yet, and what it started, which may hold its output open. One
/// that is gone already needs no signal.
#[cfg(unix)]
pub(crate) fn end(child: &mut Child) {
    use rustix::process::{Pid, Signal, kill_process_group};
    // Before the wait: until then no other process gets the number.
    let _signalled = kill_process_group(Pid::from_child(child), Signal::KILL);
    let _killed = child.kill();
    let _waited = child.wait();
}

/// The command that runs `program` without a window.
#[cfg(windows)]
pub(crate) fn command(program: &Path) -> Command {
    use std::os::windows::process::CommandExt as _;
    /// `CREATE_NO_WINDOW` of Windows.
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(program);
    command.creation_flags(NO_WINDOW);
    command
}

/// Kills `child`.
#[cfg(windows)]
pub(crate) fn end(child: &mut Child) {
    let _killed = child.kill();
    let _waited = child.wait();
}
