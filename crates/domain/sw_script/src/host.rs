//! All a script can reach.
//!
//! The calls are sync: a run has a thread of its own, and a [Host] that waits wakes at once when the run is stopped.

use crate::names::Names;
use crate::value::Value;
use core::fmt;
use std::sync::Arc;
use sw_api_types::{SessionSpan, SessionTime};
use sw_script_api::{RunProgress, TextPlace};

/// The arguments of a call.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Args {
    /// None.
    #[default]
    None,
    /// In the order of the definition.
    Positional(Vec<Value>),
    /// By name.
    Named(Vec<(String, Value)>),
}

/// What a script does at a path.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// Calls the method.
    Call(Args),
    /// Reads the property, or the valid indices of an array.
    Read,
    /// Writes the property.
    Write(Value),
    /// Sends the items to the sink, in order.
    Send(Vec<Value>),
}

/// One command of a script.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    /// Its path, with indices: `devices.pw0.uart[1].send`.
    pub path: String,
    /// What it does there.
    pub op: Op,
}

/// A stream a script opened, by the order it opened them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StreamId(pub u32);

/// What a wait for the next item of a stream gave.
#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    /// The item.
    Item(Value),
    /// None came in time; a later one may.
    TimedOut,
    /// The stream ended: no other item comes.
    Ended,
}

/// Why the host did not do what a script asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    /// The run was stopped: the script ends here, and may not catch it.
    Stopped,
    /// The command failed or was refused; the script may catch it.
    Failed(String),
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stopped => f.write_str("the script was stopped"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

impl core::error::Error for HostError {}

/// Whether a script goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "a script that is to end ends at this step"]
pub enum Go {
    /// It does.
    On,
    /// It was stopped, or its `on_end` ran for too long.
    End,
}

/// All a running script can reach: the commands, the time, its output.
pub trait Host: Send + Sync {
    /// The commands there are, as last read.
    fn names(&self) -> Arc<Names>;

    /// The commands there are now, for a name [Self::names] does not have: a device may have connected since. A host
    /// reads them at most once a second.
    fn names_again(&self) -> Arc<Names> {
        self.names()
    }

    /// Does `call` and answers its result; a method's own error is a [HostError::Failed].
    ///
    /// # Errors
    ///
    /// [HostError::Stopped] when the run was stopped before the answer, [HostError::Failed] for every other reason.
    fn call(&self, call: &Call) -> Result<Value, HostError>;

    /// Opens the stream at `path`.
    ///
    /// # Errors
    ///
    /// As [Self::call].
    fn open(&self, path: &str, args: &Args) -> Result<StreamId, HostError>;

    /// The next item of `stream`, waited for until `until` when one is given.
    ///
    /// # Errors
    ///
    /// As [Self::call].
    fn next(&self, stream: StreamId, until: Option<SessionTime>) -> Result<Next, HostError>;

    /// Closes `stream`.
    fn close(&self, stream: StreamId);

    /// The session's time now.
    fn now(&self) -> SessionTime;

    /// Waits until `at`.
    ///
    /// # Errors
    ///
    /// [HostError::Stopped] when the run was stopped before.
    fn sleep_until(&self, at: SessionTime) -> Result<(), HostError>;

    /// Waits for `span`.
    ///
    /// # Errors
    ///
    /// Those of [Self::sleep_until].
    fn sleep(&self, span: SessionSpan) -> Result<(), HostError> {
        let now = self.now().raw();
        self.sleep_until(SessionTime::new(SessionSpan::new(now.saturating_add(span.get()))))
    }

    /// Prints `text`, a line or more.
    fn print(&self, text: &str);

    /// Says how far the script is.
    fn progress(&self, progress: RunProgress);

    /// Says where in the text the script is.
    fn at(&self, place: TextPlace);

    /// Counts `steps` more and waits while the run is paused. The language calls it at least every
    /// [STEPS_PER_LOOK] steps.
    fn step(&self, steps: crate::Steps) -> Go;

    /// Whether the run is paused: the next [Self::step] waits until it goes on.
    fn is_held(&self) -> bool {
        false
    }

    /// What runs the script died: a wait under way ends at once, as at a stop.
    fn lost(&self) {}

    /// The script ended or was stopped: from here on its `on_end` runs, for a short time that no stop ends.
    fn ending(&self);
}

/// Most steps a language computes between two calls of [Host::step]. One step can be a call over a text of a megabyte,
/// and a stop waits for all of them.
pub const STEPS_PER_LOOK: crate::Steps = crate::Steps::new(64);
