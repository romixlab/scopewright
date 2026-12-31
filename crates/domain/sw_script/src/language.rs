//! What a language of scripts gives. `sw_script_rhai` is the one there is.

use crate::analysis::{MadeTrack, Samples};
use crate::host::Host;
use crate::limits::Limits;
use crate::look::Look;
use crate::safe::Safe;
use crate::table::Table;
use crate::value::Value;
use core::fmt;
use std::sync::Arc;
use sw_api_types::Effects;
use sw_decode_api::DecoderKind;
use sw_filter::{Filter, FilterError, Names};
use sw_script_api::{ScriptUse, Severity, TextPlace};
use ww_si::Bytes;

/// Reads the texts of scripts and runs them.
pub trait Language: Send + Sync {
    /// What this system does not close to a script that runs, as a sentence for the person who starts one; `None` when
    /// there is nothing to say.
    fn stays_open(&self) -> Option<String> {
        None
    }

    /// Checks `text` without running it.
    fn check(&self, text: &str, used_as: ScriptUse, table: &Table) -> Checked;

    /// Runs the program `text`, waited for on the calling thread, then the `on_end` it gave, also after an error and a stop.
    ///
    /// # Errors
    ///
    /// What ended it before its end.
    fn run(&self, text: &str, host: &Arc<dyn Host>, limits: &Limits) -> Result<(), Fault>;

    /// Runs the analysis `text` over `input` with `settings`, while `go` says to go on.
    ///
    /// # Errors
    ///
    /// What ended it before its end.
    fn analyse(
        &self,
        text: &str,
        input: &Arc<dyn Samples>,
        settings: &Value,
        limits: &Limits,
        go: Arc<dyn Fn() -> crate::Go + Send + Sync>,
    ) -> Result<Vec<MadeTrack>, Fault>;

    /// The settings the analysis `text` names, a map of name and value; [Value::Unit] when it names none, as in a
    /// language without them.
    ///
    /// # Errors
    ///
    /// What ended it before its end.
    fn settings(&self, _text: &str, _limits: &Limits, _go: Arc<dyn Fn() -> crate::Go + Send + Sync>) -> Result<Value, Fault> {
        Ok(Value::Unit)
    }

    /// The decoder `text` as a kind called `name`, whose decoders run while `go` says to go on.
    ///
    /// # Errors
    ///
    /// When the text is no decoder.
    fn decoder(&self, name: &str, text: &str, limits: &Limits, go: Arc<dyn Fn() -> crate::Go + Send + Sync>) -> Result<DecoderKind, Fault>;

    /// The filter `text` over items with the fields `names` (TL-380), one expression; an empty text passes every item.
    ///
    /// # Errors
    ///
    /// Where the text is wrong and why; for any text in a language without them.
    fn filter(&self, _text: &str, _names: &dyn Names) -> Result<Filter, FilterError> {
        Err(FilterError::NotYet { at: Bytes::new(0), what: "expressions" })
    }

    /// The look `text` (SCR-12), which runs while `go` says to go on.
    ///
    /// # Errors
    ///
    /// When the text is no look, as in a language without them.
    fn look(&self, _text: &str, _limits: &Limits, _go: Arc<dyn Fn() -> crate::Go + Send + Sync>) -> Result<Box<dyn Look>, Fault> {
        Err(Fault {
            kind: FaultKind::Script,
            at: None,
            message: "this language shows no items".to_owned(),
        })
    }
}

/// One thing a check noted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Noted {
    /// How much it matters.
    pub severity: Severity,
    /// Where; `None` when it has no place in the text.
    pub at: Option<TextPlace>,
    /// What.
    pub message: String,
}

/// A command a text names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// Where.
    pub at: TextPlace,
    /// Its path, `[*]` for an index; `None` when the text does not name it.
    pub path: Option<String>,
    /// Its effects; destructive ones when it is not named.
    pub effects: Effects,
}

/// What a language found in a text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Checked {
    /// Errors and warnings.
    pub findings: Vec<Noted>,
    /// The commands it names.
    pub calls: Vec<Named>,
    /// Whether it gives an `on_end`.
    pub has_on_end: bool,
    /// The values it declares as safe, in its order.
    pub safe: Vec<Safe>,
}

/// What kind of end a [Fault] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultKind {
    /// The script was stopped.
    Stopped,
    /// The text has an error, or it met one.
    Script,
    /// It passed one of its [Limits].
    Limit,
    /// What ran it died, so its `on_end` did not run.
    Died,
}

/// What ended a script before its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// What kind.
    pub kind: FaultKind,
    /// Where; `None` when it has no place in the text.
    pub at: Option<TextPlace>,
    /// What, with the values it met.
    pub message: String,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.at {
            Some(at) => write!(f, "line {}: {}", at.line, self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl core::error::Error for Fault {}
