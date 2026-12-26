//! What ended a script before its end.

use crate::engine::Failed;
use crate::meter::Meter;
use core::fmt;
use rhai::{EvalAltResult, Position};

/// A place in a script's text; the first line and the first character are 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Place {
    /// The line.
    pub line: u32,
    /// The character in the line.
    pub column: u32,
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}, character {}", self.line, self.column)
    }
}

/// What kind of end a [Fault] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultKind {
    /// The script was stopped.
    Stopped,
    /// The text has an error, or it met one.
    Script,
    /// It passed one of its limits.
    Limit,
}

/// What ended a script before its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// What kind.
    pub kind: FaultKind,
    /// Where; `None` when it has no place in the text.
    pub at: Option<Place>,
    /// What, with the values it met.
    pub message: String,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(at) = self.at {
            write!(f, "{at}: ")?;
        }
        f.write_str(&self.message)
    }
}

impl core::error::Error for Fault {}

/// `position` as a place of the text.
#[must_use]
pub fn place(position: Position) -> Option<Place> {
    let number = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
    let line = number(position.line()?);
    Some(Place { line, column: position.position().map_or(1, number) })
}

/// `error` as the fault that ended a script.
#[must_use]
pub fn fault(mut error: Failed, meter: &Meter) -> Fault {
    let at = place(error.unwrap_inner().position()).or_else(|| place(error.position()));
    while let EvalAltResult::ErrorInFunctionCall(_, _, inner, _) = *error {
        error = inner;
    }
    error.clear_position();
    let is_limit = matches!(
        *error,
        EvalAltResult::ErrorTooManyOperations(_)
            | EvalAltResult::ErrorTooManyVariables(_)
            | EvalAltResult::ErrorStackOverflow(_)
            | EvalAltResult::ErrorDataTooLarge(..)
    );
    let is_ended = matches!(*error, EvalAltResult::ErrorTerminated(..));
    match meter.ended().filter(|_| is_ended) {
        Some(kind) => Fault { kind, at, message: meter.why().to_owned() },
        None => {
            let kind = if is_limit { FaultKind::Limit } else { FaultKind::Script };
            Fault { kind, at, message: message(&error) }
        }
    }
}

/// What `error` says, with the values it met: the text itself for one the script or a command gave.
fn message(error: &EvalAltResult) -> String {
    match error {
        EvalAltResult::ErrorRuntime(value, _) if value.is_string() => value.to_string(),
        EvalAltResult::ErrorArrayBounds(length, index, _) => format!("index {index} of a list with {length}"),
        EvalAltResult::ErrorStringBounds(length, index, _) => format!("index {index} of a text with {length} characters"),
        EvalAltResult::ErrorBitFieldBounds(length, index, _) => format!("bit {index} of a number with {length}"),
        EvalAltResult::ErrorPropertyNotFound(name, _) => format!("the map has no `{name}`"),
        EvalAltResult::ErrorFunctionNotFound(name, _) => format!("there is no function `{name}`"),
        EvalAltResult::ErrorMismatchDataType(wanted, met, _) if !wanted.is_empty() && !met.is_empty() => {
            format!("{met} where {wanted} is needed")
        }
        error => error.to_string(),
    }
}
