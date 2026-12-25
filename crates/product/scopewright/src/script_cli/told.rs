//! What is told of a run on the demo: its output, its progress, how it ended, and the exit code that follows.

use super::{INTERRUPTED, Output, Stopping, broken, place};
use serde_json::{Value, json};
use std::process::ExitCode;
use sw_script_api::{OutputLineOwned, ScriptErrorOwned, ScriptRunEventOwned, ScriptRunOwned, ScriptRunStateOwned};
use vc_ui::{ExitError, Paint, Untrusted};

/// Why the run was told to stop.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Asked {
    Interrupt,
    Time,
}

/// What was told of a run so far.
#[derive(Default)]
pub(super) struct Told {
    /// The line that comes next.
    next: u32,
    /// The lines that made room for others before they were written.
    lost: u32,
    /// The progress last told, as a person reads it.
    progress: Option<String>,
    /// Why the run was told to stop.
    asked: Option<Asked>,
}

impl Told {
    /// Takes in why the run was told to stop; the error is that it could not be.
    pub(super) fn stopping(&mut self, stopping: Stopping, output: &mut Output<'_>) -> Result<(), ExitError> {
        let asked = stopping?;
        if asked == Asked::Time {
            self.asked = self.asked.or(Some(asked));
            return Ok(());
        }
        self.asked = Some(asked);
        if output.json {
            return Ok(());
        }
        output.note("Stopping: its on_end runs now. Ctrl-C again ends at once.")
    }

    /// Tells `event` of the run.
    pub(super) fn tell(&mut self, event: ScriptRunEventOwned, output: &mut Output<'_>) -> Result<(), ExitError> {
        match event {
            ScriptRunEventOwned::Printed(line) => self.printed(&line, output),
            // the end is told from the run's status, once
            ScriptRunEventOwned::Info(run) if run.ended.is_some() => Ok(()),
            ScriptRunEventOwned::Info(run) if output.json => output.event(&state(&run, "state")),
            ScriptRunEventOwned::Info(run) => self.progressed(&run, output),
            ScriptRunEventOwned::Unknown(_) => Ok(()),
        }
    }

    /// Tells `line`, and before it how many went missing since the last one.
    fn printed(&mut self, line: &OutputLineOwned, output: &mut Output<'_>) -> Result<(), ExitError> {
        let number = line.line.get();
        let lost = number.saturating_sub(self.next);
        self.next = number.saturating_add(1);
        self.lost = self.lost.saturating_add(lost);
        if output.json {
            if lost > 0 {
                output.event(&json!({ "event": "lost", "lines": lost }))?;
            }
            let at = line.at.raw();
            return output.event(&json!({ "event": "printed", "index": number, "at_ns": at, "text": line.text.as_str() }));
        }
        if lost > 0 {
            output.note(format_args!("{lost} lines were printed faster than they could be written, and are lost"))?;
        }
        writeln!(output.out, "{}", Untrusted(&line.text)).map_err(broken)
    }

    /// Tells a person how far `run` is, when that changed.
    fn progressed(&mut self, run: &ScriptRunOwned, output: &mut Output<'_>) -> Result<(), ExitError> {
        let progress = run.progress.map(|progress| format!("{} of {}", progress.done.get(), progress.of.get()));
        if progress.is_none() || progress == self.progress {
            return Ok(());
        }
        self.progress = progress;
        output.note(self.progress.as_deref().unwrap_or_default())
    }

    /// Tells how `run` ended and what it left on; the exit code of it.
    pub(super) fn end(&self, run: &ScriptRunOwned, output: &mut Output<'_>) -> Result<ExitCode, ExitError> {
        let code = self.code(&run.state);
        if output.json {
            let mut ended = state(run, "ended");
            if let (ScriptRunStateOwned::Stopped, Some(asked)) = (&run.state, self.asked) {
                ended["stopped_by"] = json!(match asked {
                    Asked::Time => "time",
                    Asked::Interrupt => "ctrl-c",
                });
            }
            output.event(&ended)?;
            return Ok(code);
        }
        self.ended(&run.state, output)?;
        for left in run.left_on.iter() {
            let off = left.off.as_ref().map(|off| format!("; {} switches it off", Untrusted(off))).unwrap_or_default();
            output.note(format_args!("Left on: {}{off}", Untrusted(&left.path)))?;
        }
        Ok(code)
    }

    /// The exit code of a run that ended in `state`: a failure too when lines were lost.
    fn code(&self, state: &ScriptRunStateOwned) -> ExitCode {
        // a reader must not take the output for all of it
        let good = if self.lost > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS };
        match state {
            ScriptRunStateOwned::Done => good,
            ScriptRunStateOwned::Stopped if self.asked == Some(Asked::Time) => good,
            ScriptRunStateOwned::Stopped => ExitCode::from(INTERRUPTED),
            _ => ExitCode::FAILURE,
        }
    }

    /// Tells a person that the run ended in `state`.
    fn ended(&self, state: &ScriptRunStateOwned, output: &mut Output<'_>) -> Result<(), ExitError> {
        let paint = Paint::stderr();
        match state {
            ScriptRunStateOwned::Done => output.note(paint.good("Done.")),
            ScriptRunStateOwned::Stopped if self.asked == Some(Asked::Time) => output.note("Stopped: its --time is over."),
            ScriptRunStateOwned::Stopped => output.note("Stopped."),
            ScriptRunStateOwned::Failed { error } => output.placed(error.at, paint.err(&Untrusted(&error.message).to_string())),
            other => output.note(format_args!("The run ended in a state this version does not know: {other:?}")),
        }
    }
}

/// The run as the event `event`.
fn state(run: &ScriptRunOwned, event: &str) -> Value {
    let mut told = json!({ "event": event, "state": name(&run.state), "steps": run.steps.get(), "lines": run.lines.get() });
    match &run.state {
        ScriptRunStateOwned::Calling { path } | ScriptRunStateOwned::Asking { path } => told["path"] = json!(path.as_str()),
        ScriptRunStateOwned::Failed { error } => failed(&mut told, error),
        _ => place(&mut told, run.at),
    }
    if let Some(progress) = run.progress {
        told["progress"] = json!({ "done": progress.done.get(), "of": progress.of.get() });
    }
    if run.ended.is_some() {
        let left = run.left_on.iter().map(|left| {
            let (off, before) = (left.off.as_ref().map(|off| off.as_str()), left.before.as_ref().map(|before| before.as_str()));
            json!({ "path": left.path.as_str(), "off": off, "before": before })
        });
        told["left_on"] = left.collect();
    }
    told
}

/// The name of `state` in an event.
fn name(state: &ScriptRunStateOwned) -> &'static str {
    match state {
        ScriptRunStateOwned::Computing => "computing",
        ScriptRunStateOwned::Calling { .. } => "calling",
        ScriptRunStateOwned::Asking { .. } => "asking",
        ScriptRunStateOwned::Waiting => "waiting",
        ScriptRunStateOwned::Paused => "paused",
        ScriptRunStateOwned::Ending => "ending",
        ScriptRunStateOwned::Done => "done",
        ScriptRunStateOwned::Stopped => "stopped",
        ScriptRunStateOwned::Failed { .. } => "failed",
        ScriptRunStateOwned::Unknown(_) => "unknown",
    }
}

fn failed(told: &mut Value, error: &ScriptErrorOwned) {
    place(told, error.at);
    told["message"] = json!(error.message.as_str());
}
