//! The host's ends of a program's streams on a tokio runtime, for a link that never blocks a thread of the app.

use std::io;
#[cfg(unix)]
use std::os::fd::OwnedFd as Handle;
#[cfg(windows)]
use std::os::windows::io::OwnedHandle as Handle;
#[cfg(target_os = "linux")]
use ww_si::Bytes;

/// What a pipe holds, the most Linux gives a program without rights. In its usual 64 KiB a message of some MiB goes in many
/// small steps, for each of which both programs wake.
#[cfg(target_os = "linux")]
const PIPE_ROOM: Bytes<u32> = Bytes::new(1 << 20);

/// The end of a program's input on a runtime.
#[cfg(unix)]
pub type AsyncInput = tokio::net::unix::pipe::Sender;
/// The end of a program's output on a runtime.
#[cfg(unix)]
pub type AsyncOutput = tokio::net::unix::pipe::Receiver;
/// The end of a program's input on a runtime: a call that waits does so on one of its threads.
#[cfg(windows)]
pub type AsyncInput = tokio::fs::File;
/// The end of a program's output on a runtime: a call that waits does so on one of its threads.
#[cfg(windows)]
pub type AsyncOutput = tokio::fs::File;

/// The pipes `input` and `output`, those of [start](crate::start) or any others, on the runtime that this is called in.
///
/// # Errors
///
/// They are no pipes, or the runtime does not take them.
///
/// # Panics
///
/// Outside a tokio runtime with its input and output on.
#[cfg(unix)]
pub fn on_runtime(input: impl Into<Handle>, output: impl Into<Handle>) -> io::Result<(AsyncInput, AsyncOutput)> {
    let (input, output) = (input.into(), output.into());
    for pipe in [&input, &output] {
        widen(pipe);
    }
    Ok((AsyncInput::from_owned_fd(input)?, AsyncOutput::from_owned_fd(output)?))
}

/// Gives `pipe` room for [PIPE_ROOM]. A system that refuses it, as it does past what one person's pipes may hold, leaves the
/// pipe as it was, which is slower and nothing else.
#[cfg(target_os = "linux")]
fn widen(pipe: &Handle) {
    rustix::pipe::fcntl_setpipe_size(pipe, PIPE_ROOM.get() as usize).ok();
}

/// Only Linux lets a program say how much a pipe holds.
#[cfg(all(unix, not(target_os = "linux")))]
const fn widen(_: &Handle) {}

/// The pipes `input` and `output`, those of [start](crate::start) or any others, for a tokio runtime.
///
/// A read that waits holds one of the runtime's threads until the program ends: shut the runtime down in the background.
///
/// # Errors
///
/// None here; the other systems register each pipe, which may fail.
#[cfg(windows)]
pub fn on_runtime(input: impl Into<Handle>, output: impl Into<Handle>) -> io::Result<(AsyncInput, AsyncOutput)> {
    let file = |end: Handle| tokio::fs::File::from_std(end.into());
    Ok((file(input.into()), file(output.into())))
}
