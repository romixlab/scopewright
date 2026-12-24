//! `scopewright script` (SCR-1): checks a script and tries it on the demo dongle, without a window.
//!
//! It opens a session of its own in RAM, with the pretend dongle and nothing of this PC: no hub, no folder, no saved
//! setting. What the script prints goes to the standard output, everything else to the standard error; with `--json`
//! each event is one object a line on the standard output. A text of a script or a device is escaped for the terminal.

use crate::cli::{Script, ScriptUsed};
use core::error::Error;
use core::fmt::Display;
use exact_units::Millis;
use futures_lite::StreamExt as _;
use futures_lite::future::or;
use serde_json::{Value, json};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_commands::{Clock as _, Commands, Served, SystemClock, Threads};
use sw_demo_dongle::DemoPortwright;
use sw_devices::{DemoDevice, DemoMaker as _, DemoPort, NoDevices};
use sw_script_api::{
    CheckReportOwned, NewScriptOwned, SCRIPT_TEXT_MAX, ScriptErrorOwned, ScriptId, ScriptRunEventOwned, ScriptRunId, ScriptRunOn,
    ScriptRunOwned, ScriptRunSpec, ScriptRunStateOwned, ScriptUse, Scripts as _, Severity, TextPlace,
};
use sw_script_rhai::Rhai;
use sw_settings::ScriptsSettings;
use vc_ui::{Exit, ExitError, Paint, Untrusted};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The exit code of a script stopped with Ctrl-C, as a shell gives it for the signal.
const INTERRUPTED: u8 = 130;
/// The role of the demo dongle, the first one a real dongle gets.
const ROLE: &str = "pw0";
/// The name of the script in the session, which holds no other.
const NAME: &str = "script";
/// Which record the session would be of; it is never stored.
const RECORD: [u8; 16] = [0; 16];

/// Where the answer goes.
struct Output<'a> {
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
    /// The script's file as findings name it, escaped.
    file: String,
    /// One JSON object an event, all of them to `out`.
    json: bool,
}

impl Output<'_> {
    /// A line about the run, for a person.
    fn note(&mut self, line: impl Display) -> Result<(), ExitError> {
        writeln!(self.err, "{line}").map_err(broken)
    }

    /// One event, for a program.
    fn event(&mut self, event: &Value) -> Result<(), ExitError> {
        writeln!(self.out, "{event}").map_err(broken)
    }

    /// `FILE:LINE:COLUMN: message`; without the numbers for what has no place in the text.
    fn placed(&mut self, at: Option<TextPlace>, message: impl Display) -> Result<(), ExitError> {
        let file = self.file.clone();
        match at {
            Some(at) => self.note(format_args!("{file}:{}:{}: {message}", at.line, at.column)),
            None => self.note(format_args!("{file}: {message}")),
        }
    }
}

/// Runs `scopewright script`; the code is the script's, an error is one of the command itself.
pub fn run(command: &Script, out: &mut dyn Write, err: &mut dyn Write) -> Result<ExitCode, ExitError> {
    let (file, json) = match command {
        Script::Check { file, json, .. } | Script::Test { file, json, .. } => (file, *json),
        // TODO(SCR-1): run it in the open window, over the local socket
        Script::Run { .. } => {
            let why = "a script cannot be started in the open window from here yet: start it in the window, or try it on \
                       the demo dongle with `scopewright script test FILE`";
            return Err(Exit::BAD_ARGS.error(why));
        }
    };
    if let Script::Test { used_as, input, .. } = command {
        testable(*used_as, input.is_some())?;
    }
    let text = read(file)?;
    let name = if is_stdin(file) {
        "<stdin>".to_owned()
    } else {
        file.display().to_string()
    };
    let mut output = Output { out, err, file: Untrusted(&name).to_string(), json };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        // the signal and the time limit are heard on it, however fast the script prints
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(|error| Exit::FAILURE.error("the script's session did not start").with_source(error))?;
    runtime.block_on(async {
        match command {
            Script::Test { time, .. } => test(text, *time, &mut output).await,
            Script::Check { used_as, .. } => check(text, *used_as, &mut output).await,
            Script::Run { .. } => Ok(ExitCode::SUCCESS),
        }
    })
}

/// Refuses what `test` cannot run yet.
fn testable(used_as: ScriptUsed, input: bool) -> Result<(), ExitError> {
    // TODO(SCR-1): run an analysis and a decoder on the tracks of a CSV file
    match (used_as, input) {
        (ScriptUsed::Program, false) => Ok(()),
        (ScriptUsed::Program, true) => Err(Exit::BAD_ARGS.error("a program takes no --input: it reads the session's tracks")),
        (ScriptUsed::Analysis | ScriptUsed::Decoder, _) => {
            let why = "an analysis or a decoder runs only on a recording, given with --input FILE.csv, and that is not \
                       there yet: `scopewright script check` checks its text";
            Err(Exit::BAD_ARGS.error(why))
        }
    }
}

fn is_stdin(file: &Path) -> bool {
    file.as_os_str() == "-"
}

/// The text of `file`, or of the standard input for `-`. A longer one than a script may be is refused unread.
fn read(file: &Path) -> Result<String, ExitError> {
    if is_stdin(file) {
        return bounded(std::io::stdin().lock());
    }
    let unreadable = |error| Exit::BAD_ARGS.error(format!("{} cannot be read", file.display())).with_source(error);
    let opened = File::open(file).map_err(unreadable)?;
    let size = opened.metadata().map_err(unreadable)?.len();
    if usize::try_from(size).map_or(true, |size| size > SCRIPT_TEXT_MAX) {
        return Err(too_long());
    }
    // it may have grown since
    bounded(opened)
}

/// The text `from` gives, at most as long as a script may be.
fn bounded(from: impl Read) -> Result<String, ExitError> {
    let mut bytes = Vec::new();
    let most = u64::try_from(SCRIPT_TEXT_MAX).unwrap_or(u64::MAX).saturating_add(1);
    from.take(most)
        .read_to_end(&mut bytes)
        .map_err(|error| Exit::BAD_ARGS.error("the script cannot be read").with_source(error))?;
    if bytes.len() > SCRIPT_TEXT_MAX {
        return Err(too_long());
    }
    String::from_utf8(bytes).map_err(|error| Exit::BAD_ARGS.error("the script is no UTF-8 text").with_source(error))
}

fn too_long() -> ExitError {
    Exit::BAD_ARGS.error(format!("the script is longer than {} KiB, the most a script may have", SCRIPT_TEXT_MAX / 1024))
}

/// A session with one script and the demo dongle as `pw0`.
struct Bench {
    commands: Commands,
    script: ScriptId,
    /// The dongle whose commands the check knows; a run gets another one.
    _device: Arc<dyn DemoDevice>,
}

impl Bench {
    async fn open(text: String, used_as: ScriptUse) -> Result<Self, ExitError> {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("person", Settings::default(), clock.now()).map_err(not_open)?;
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), RECORD);
        commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
        commands.use_hub(Arc::new(DemoPort::new(Arc::new(NoDevices), Arc::new(DemoPortwright))));
        let device = DemoPortwright.start().await.map_err(not_open)?;
        commands.mount(ROLE, device.api()).map_err(not_open)?;
        let new = NewScriptOwned {
            name: MaxLen::new(NAME.to_owned()).map_err(not_open)?,
            used_as,
            text: MaxLen::new(text).map_err(not_open)?,
        };
        let script = commands.clone().served().scripts().create(&person(), new).await.map_err(not_open)?;
        Ok(Self { commands, script, _device: device })
    }

    fn served(&self) -> Served {
        self.commands.clone().served()
    }

    /// What the check finds, told; whether the script can run.
    async fn report(&self, output: &mut Output<'_>) -> Result<(CheckReportOwned, bool), ExitError> {
        let report = self.served().scripts().check(&person(), self.script).await.map_err(refused)?;
        for finding in report.findings.iter() {
            let warning = finding.severity == Severity::Warning;
            if output.json {
                let severity = if warning { "warning" } else { "error" };
                let mut event = json!({ "event": "finding", "severity": severity });
                place(&mut event, finding.error.at);
                event["message"] = json!(finding.error.message.as_str());
                output.event(&event)?;
            } else {
                let kind = if warning { "warning: " } else { "" };
                output.placed(finding.error.at, format_args!("{kind}{}", Untrusted(&finding.error.message)))?;
            }
        }
        let sound = report.findings.iter().all(|finding| finding.severity == Severity::Warning);
        Ok((report, sound))
    }
}

/// `scopewright script check`: the findings, then the commands the script calls.
async fn check(text: String, used_as: ScriptUsed, output: &mut Output<'_>) -> Result<ExitCode, ExitError> {
    let bench = Bench::open(text, used_as.into()).await?;
    let (report, sound) = bench.report(output).await?;
    if output.json {
        for call in report.calls.iter() {
            let effects: Vec<&str> = call.effects.names().collect();
            let mut event = json!({ "event": "command", "path": call.path.as_ref().map(|path| path.as_str()), "effects": effects });
            place(&mut event, Some(call.at));
            output.event(&event)?;
        }
        output.event(&json!({ "event": "checked", "ok": sound, "more": report.more }))?;
        return Ok(checked(sound));
    }
    if used_as == ScriptUsed::Program {
        output.note(if report.calls.is_empty() {
            "It calls no command."
        } else {
            "What it will do:"
        })?;
    }
    for call in report.calls.iter() {
        let path = call.path.as_ref().map_or("a command its text does not name", |path| path.as_str());
        output.note(format_args!("  {} ({}), line {}", Untrusted(path), call.effects, call.at.line))?;
    }
    if report.more {
        output.note("There is more than a check lists: fix or shorten the script and check it again.")?;
    }
    let paint = Paint::stderr();
    output.note(if sound {
        paint.good("The script can run.")
    } else {
        paint.err("The script cannot run.")
    })?;
    Ok(checked(sound))
}

fn checked(sound: bool) -> ExitCode {
    if sound { ExitCode::SUCCESS } else { Exit::BAD_ARGS.into() }
}

/// What a run waits for, whichever comes first.
enum Heard {
    /// Ctrl-C, or why it cannot be heard.
    Interrupt(std::io::Result<()>),
    /// The time of `--time` is over.
    TimeOver,
    /// The next event of the run; `None` after its end.
    Event(Option<Result<ScriptRunEventOwned, wire_weaver::call::Error>>),
}

/// Why the run was told to stop.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    Interrupt,
    Time,
}

type Waiting<T> = Pin<Box<dyn Future<Output = T> + Send>>;

fn interrupt() -> Waiting<std::io::Result<()>> {
    Box::pin(tokio::signal::ctrl_c())
}

/// `scopewright script test`: the script on the demo, its events as they come.
async fn test(text: String, time: Option<Millis<u64>>, output: &mut Output<'_>) -> Result<ExitCode, ExitError> {
    let bench = Bench::open(text, ScriptUse::Program).await?;
    let (report, sound) = bench.report(output).await?;
    if !sound {
        return Ok(checked(sound));
    }
    let spec = ScriptRunSpec {
        script: bench.script,
        revision: report.revision,
        on: ScriptRunOn::Demo,
        seen: false,
    };
    let run = bench.served().scripts().run(&person(), spec).await.map_err(refused)?;
    let ((), mut events) = bench.served().scripts().follow(&person(), run).await.map_err(refused)?.map_err(refused)?;
    let mut interrupted = interrupt();
    let mut over: Waiting<()> = match time {
        Some(time) => Box::pin(tokio::time::sleep(Duration::from(time))),
        None => Box::pin(core::future::pending()),
    };
    let mut asked = None;
    let mut told = Told::default();
    loop {
        // the events come last: a script that prints without a pause must not keep a Ctrl-C waiting
        let heard = or(
            async { Heard::Interrupt((&mut interrupted).await) },
            or(
                async {
                    (&mut over).await;
                    Heard::TimeOver
                },
                async { Heard::Event(events.next().await) },
            ),
        );
        match heard.await {
            Heard::Interrupt(Ok(())) if asked == Some(Asked::Interrupt) => return Ok(ExitCode::from(INTERRUPTED)),
            Heard::Interrupt(Ok(())) => {
                asked = Some(Asked::Interrupt);
                interrupted = interrupt();
                if !output.json {
                    output.note("Stopping: its on_end runs now. Ctrl-C again ends at once.")?;
                }
                stop(&bench, run).await?;
            }
            Heard::Interrupt(Err(error)) => {
                // Ctrl-C then ends the process by itself
                output.note(format_args!("Ctrl-C will not let on_end run: {error}"))?;
                interrupted = Box::pin(core::future::pending());
            }
            Heard::TimeOver => {
                asked = asked.or(Some(Asked::Time));
                over = Box::pin(core::future::pending());
                stop(&bench, run).await?;
            }
            Heard::Event(Some(event)) => told.tell(event.map_err(refused)?, output)?,
            Heard::Event(None) => break,
        }
    }
    let ended = bench.served().scripts().status(&person(), run).await.map_err(refused)?;
    end(&ended, asked, output)
}

async fn stop(bench: &Bench, run: ScriptRunId) -> Result<(), ExitError> {
    bench.served().scripts().stop(&person(), run).await.map_err(refused)
}

/// What was told of a run so far.
#[derive(Default)]
struct Told {
    /// The line that comes next.
    // spirit-level: allow(exact-units-plain-number) a line's number as it is printed
    next: u32,
    /// The progress last told, as a person reads it.
    progress: Option<String>,
}

impl Told {
    fn tell(&mut self, event: ScriptRunEventOwned, output: &mut Output<'_>) -> Result<(), ExitError> {
        match event {
            ScriptRunEventOwned::Printed(line) => {
                let number = line.line.get();
                let lost = number.saturating_sub(self.next);
                self.next = number.saturating_add(1);
                if output.json {
                    let at = line.at.raw();
                    return output.event(&json!({ "event": "printed", "index": number, "at_ns": at, "text": line.text.as_str() }));
                }
                if lost > 0 {
                    output.note(format_args!("{lost} lines were printed faster than they could be written, and are lost"))?;
                }
                writeln!(output.out, "{}", Untrusted(&line.text)).map_err(broken)
            }
            // the end is told from the run's status, once
            ScriptRunEventOwned::Info(run) if run.ended.is_some() => Ok(()),
            ScriptRunEventOwned::Info(run) if output.json => output.event(&state(&run, "state")),
            ScriptRunEventOwned::Info(run) => {
                let progress = run.progress.map(|progress| format!("{} of {}", progress.done.get(), progress.of.get()));
                if progress.is_none() || progress == self.progress {
                    return Ok(());
                }
                self.progress = progress;
                output.note(self.progress.as_deref().unwrap_or_default())
            }
            ScriptRunEventOwned::Unknown(_) => Ok(()),
        }
    }
}

/// Tells how `run` ended; the exit code of it.
fn end(run: &ScriptRunOwned, asked: Option<Asked>, output: &mut Output<'_>) -> Result<ExitCode, ExitError> {
    let code = match &run.state {
        ScriptRunStateOwned::Done => ExitCode::SUCCESS,
        ScriptRunStateOwned::Stopped if asked == Some(Asked::Time) => ExitCode::SUCCESS,
        ScriptRunStateOwned::Stopped => ExitCode::from(INTERRUPTED),
        _ => ExitCode::FAILURE,
    };
    if output.json {
        output.event(&state(run, "ended"))?;
        return Ok(code);
    }
    let paint = Paint::stderr();
    match &run.state {
        ScriptRunStateOwned::Done => output.note(paint.good("Done."))?,
        ScriptRunStateOwned::Stopped if asked == Some(Asked::Time) => output.note("Stopped: its --time is over.")?,
        ScriptRunStateOwned::Stopped => output.note("Stopped.")?,
        ScriptRunStateOwned::Failed { error } => output.placed(error.at, paint.err(&Untrusted(&error.message).to_string()))?,
        other => output.note(format_args!("The run ended in a state this version does not know: {other:?}"))?,
    }
    for left in run.left_on.iter() {
        let off = left.off.as_ref().map(|off| format!("; {} switches it off", Untrusted(off))).unwrap_or_default();
        output.note(format_args!("Left on: {}{off}", Untrusted(&left.path)))?;
    }
    Ok(code)
}

/// The run as the event `event`.
fn state(run: &ScriptRunOwned, event: &str) -> Value {
    let name = match &run.state {
        ScriptRunStateOwned::Computing => "computing",
        ScriptRunStateOwned::Calling { .. } => "calling",
        ScriptRunStateOwned::Waiting => "waiting",
        ScriptRunStateOwned::Paused => "paused",
        ScriptRunStateOwned::Ending => "ending",
        ScriptRunStateOwned::Done => "done",
        ScriptRunStateOwned::Stopped => "stopped",
        ScriptRunStateOwned::Failed { .. } => "failed",
        ScriptRunStateOwned::Unknown(_) => "unknown",
    };
    let mut told = json!({ "event": event, "state": name, "steps": run.steps.get(), "lines": run.lines.get() });
    match &run.state {
        ScriptRunStateOwned::Calling { path } => told["path"] = json!(path.as_str()),
        ScriptRunStateOwned::Failed { error } => failed(&mut told, error),
        _ => place(&mut told, run.at),
    }
    if let Some(progress) = run.progress {
        told["progress"] = json!({ "done": progress.done.get(), "of": progress.of.get() });
    }
    if run.ended.is_some() {
        let left = run
            .left_on
            .iter()
            .map(|left| json!({ "path": left.path.as_str(), "off": left.off.as_ref().map(|off| off.as_str()) }));
        told["left_on"] = left.collect();
    }
    told
}

fn failed(told: &mut Value, error: &ScriptErrorOwned) {
    place(told, error.at);
    told["message"] = json!(error.message.as_str());
}

/// Adds the place `at` to `told`, when there is one.
fn place(told: &mut Value, at: Option<TextPlace>) {
    if let Some(at) = at {
        told["line"] = json!(at.line);
        told["column"] = json!(at.column);
    }
}

fn person() -> CallContext {
    CallContext::local()
}

/// The session of the command did not open.
fn not_open(error: impl Error + Send + Sync + 'static) -> ExitError {
    Exit::FAILURE.error("the script's session did not open").with_source(error)
}

/// A command of the session refused.
fn refused(error: impl Error + Send + Sync + 'static) -> ExitError {
    Exit::FAILURE.error("the script was not run").with_source(error)
}

/// A stream that took no more text, such as a pipe whose reader left.
fn broken(error: std::io::Error) -> ExitError {
    Exit::FAILURE.error("the output could not be written").with_source(error)
}

/// The time `text` says: a whole number with its unit, `500ms`, `30s`, `5min` or `2h`.
pub fn time(text: &str) -> Result<Millis<u64>, String> {
    let wrong = || format!("`{text}` is no time: a whole number above 0 with ms, s, min or h, such as 30s");
    let digits = text.find(|c: char| !c.is_ascii_digit()).ok_or_else(wrong)?;
    let (number, unit) = text.split_at(digits);
    let unit: u64 = match unit.trim_start() {
        "ms" => 1,
        "s" => 1_000,
        "min" => 60_000,
        "h" => 3_600_000,
        _ => return Err(wrong()),
    };
    let number: u64 = number.parse().map_err(|_error: core::num::ParseIntError| wrong())?;
    let time = number.checked_mul(unit).filter(|time| *time > 0).ok_or_else(wrong)?;
    Ok(Millis::new(time))
}

#[cfg(test)]
mod tests {
    use super::{SCRIPT_TEXT_MAX, bounded, time};
    use exact_units::Millis;
    use std::io::Read as _;

    #[test]
    fn a_time_has_a_number_and_a_unit() {
        for (text, ms) in [
            ("500ms", 500),
            ("30s", 30_000),
            ("30 s", 30_000),
            ("5min", 300_000),
            ("2h", 7_200_000),
        ] {
            assert_eq!(time(text), Ok(Millis::new(ms)), "{text}");
        }
        for text in [
            "",
            "30",
            "s",
            "0s",
            "-1s",
            "1.5s",
            "3 days",
            "99999999999999999999s",
            "18446744073709551615h",
        ] {
            let error = time(text).expect_err(text);
            assert!(error.contains("such as 30s"), "{text}: {error}");
        }
    }

    #[test]
    fn a_text_is_read_to_its_limit_and_no_further() {
        let longest = "a".repeat(SCRIPT_TEXT_MAX);
        assert_eq!(bounded(longest.as_bytes()).expect("as long as it may be"), longest);
        let error = bounded(std::io::repeat(b'a')).expect_err("it never ends");
        assert!(error.to_string().contains("48 KiB"), "{error}");
        let error = bounded([0xff_u8].as_slice().chain(&b"a"[..])).expect_err("no text");
        assert!(error.to_string().contains("UTF-8"), "{error}");
    }
}
