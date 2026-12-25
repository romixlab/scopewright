//! Why a program ended, from its exit status and the last of what it wrote to its standard error.

use core::fmt;
use std::process::ExitStatus;

/// Why a program is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Death {
    /// It ended by itself and well.
    Done,
    /// It took more memory than it may.
    Memory,
    /// Its calls went too deep for its stack.
    Stack,
    /// It panicked, with this message.
    Panic(String),
    /// Something else ended it, such as a signal: as the system names it.
    Killed(String),
    /// It gave up, with this said on its standard error.
    Failed(String),
}

impl fmt::Display for Death {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Done => f.write_str("it ended"),
            Self::Memory => f.write_str("it ran out of memory"),
            Self::Stack => f.write_str("its calls went too deep"),
            Self::Panic(said) => write!(f, "it crashed: {said}"),
            Self::Killed(how) => write!(f, "it was ended from outside: {how}"),
            Self::Failed(said) if said.is_empty() => f.write_str("it failed and did not say why"),
            Self::Failed(said) => write!(f, "it failed: {said}"),
        }
    }
}

/// How a program ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
    /// Why it is gone.
    pub death: Death,
}

/// What Rust's runtime writes to the standard error when an allocation fails, before it aborts.
const NO_MEMORY: &str = "memory allocation of ";
/// The same when a thread runs into the end of its stack.
const NO_STACK: &str = "has overflowed its stack";
/// `STATUS_STACK_OVERFLOW`, the exit code on Windows.
const WINDOWS_STACK: u32 = 0xc000_00fd;

/// Why a program ended with `status` after it had written `said`, the end of its standard error.
pub(crate) fn death(status: ExitStatus, said: &str) -> Death {
    if status.success() {
        return Death::Done;
    }
    if said.contains(NO_MEMORY) {
        return Death::Memory;
    }
    if said.contains(NO_STACK) || status.code().is_some_and(|code| code.cast_unsigned() == WINDOWS_STACK) {
        return Death::Stack;
    }
    if let Some((_, after)) = said.split_once("panicked at ") {
        // the place in our sources is on the first line, what happened on the next
        let message = after.lines().nth(1).unwrap_or_default();
        return Death::Panic(message.trim().to_owned());
    }
    if status.code().is_none() {
        return Death::Killed(status.to_string());
    }
    Death::Failed(said.lines().last().unwrap_or_default().trim().to_owned())
}
