//! `scopewright check FILE` (SCR-13): runs the checks of a project without a window and says which passed.
// TODO(SCR-13): it runs none yet and says so.

use crate::cli::CheckArgs;
use std::io::Write;
use std::process::ExitCode;
use vc_ui::{Exit, ExitError};

/// Runs `scopewright check` on the project `args` names.
pub fn run(_args: &CheckArgs, _out: &mut dyn Write, _err: &mut dyn Write) -> Result<ExitCode, ExitError> {
    Err(Exit::FAILURE.error("this version runs no checks of a project: without FILE, `scopewright check` checks the settings"))
}

/// A span of the project's time, as FROM..TO; an end left out is the project's.
pub fn span(text: &str) -> Result<Span, String> {
    let (from, to) = text.split_once("..").ok_or("a span is FROM..TO, as 1s..2.5s")?;
    let time = |text: &str| {
        if text.is_empty() {
            Ok(None)
        } else {
            crate::export_cli::time(text).map(Some)
        }
    };
    let span = Span { from: time(from)?, to: time(to)? };
    if span.from.zip(span.to).is_some_and(|(from, to)| from >= to) {
        return Err("the span ends before it starts, or is empty".to_owned());
    }
    Ok(span)
}

/// A span of a project's time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Its start; `None` for the project's.
    pub from: Option<exact_units::Nanos<i64>>,
    /// Its end; `None` for the project's.
    pub to: Option<exact_units::Nanos<i64>>,
}
