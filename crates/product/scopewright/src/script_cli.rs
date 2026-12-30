//! `scopewright script` (SCR-1): checks a script and tries it on the demo dongle, without a window.
//!
//! It opens a session of its own in RAM, with the pretend dongle and nothing of this PC: no hub, no folder, no saved
//! setting. What the script prints goes to the standard output, everything else to the standard error; with `--json`
//! each event is one object a line on the standard output. A text of a script or a device is escaped for the terminal.

mod told;

use self::told::{Asked, Told};
use clap::{Subcommand, ValueHint};
use core::error::Error;
use core::fmt::Display;
use exact_units::Millis;
use futures_channel::mpsc;
use futures_lite::StreamExt as _;
use futures_lite::future::{or, poll_once};
use serde_json::{Value, json};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_commands::{Commands, Served};
use sw_demo_dongle::DemoPortwright;
use sw_devices::{DemoDevice, DemoMaker as _, DemoPort, NoDevices};
use sw_script_api::{
    CheckReportOwned, NewScriptOwned, SCRIPT_TEXT_MAX, ScriptId, ScriptRevision, ScriptRunEventOwned, ScriptRunId, ScriptRunOn,
    ScriptRunSpec, ScriptUse, Scripts as _, Severity, TextPlace,
};
use sw_script_process::Processes;
use sw_script_rhai::Rhai;
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::ScriptsSettings;
use vc_ui::{Exit, ExitError, Paint, Untrusted};
use wire_weaver::CallContext;
use wire_weaver::call::ItemStream;
use ww_api::prelude::MaxLen;

/// The exit code of a script stopped with Ctrl-C, as a shell gives it for the signal.
const INTERRUPTED: u8 = 130;
/// The role of the demo dongle, the first one a real dongle gets.
const ROLE: &str = "pw0";
/// The name of the script in the session, which holds no other.
const NAME: &str = "script";
/// Which record the session would be of; it is never stored.
const RECORD: [u8; 16] = [0; 16];

/// What `script` does.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum Script {
    /// Print what is wrong in a script as FILE:LINE:COLUMN: message, and the commands it will call
    #[command(after_help = "Examples:\n  scopewright script check bench.rhai                  a program\n  \
                            scopewright script check pmbus.rhai --use decoder    a decoder")]
    Check {
        /// The script; - reads standard input
        #[arg(value_name = "FILE", value_hint = ValueHint::FilePath)]
        file: PathBuf,
        /// What the script is for
        #[arg(long = "use", value_enum, default_value_t, value_name = "USE")]
        used_as: ScriptUsed,
        /// Print one JSON object per finding and command
        #[arg(long)]
        json: bool,
    },
    /// Run a script against the demo dongle, pw0, in a session of its own: no real device, no file
    #[command(after_help = "Examples:\n  scopewright script test bench.rhai               until it ends\n  \
                            scopewright script test bench.rhai --time 30s    30 s at most; that is no failure")]
    Test {
        /// The script; - reads standard input
        #[arg(value_name = "FILE", value_hint = ValueHint::FilePath)]
        file: PathBuf,
        /// What the script is for; only a program runs so far
        #[arg(long = "use", value_enum, default_value_t, value_name = "USE")]
        used_as: ScriptUsed,
        /// The recording an analysis or a decoder runs on; not there yet
        #[arg(long, value_name = "FILE.csv", value_hint = ValueHint::FilePath)]
        input: Option<PathBuf>,
        /// Stop it after TIME, such as 500ms, 30s, 5min or 2h; its on_end still runs
        #[arg(long, value_name = "TIME", value_parser = time)]
        time: Option<exact_units::Millis<u64>>,
        /// Print one JSON object per event
        #[arg(long)]
        json: bool,
    },
    /// Run a script in the open window; not there yet, `test` runs it on the demo dongle
    #[command(after_help = "Examples:\n  scopewright script run bench.rhai")]
    Run {
        /// The script; - reads standard input
        #[arg(value_name = "FILE", value_hint = ValueHint::FilePath)]
        file: PathBuf,
    },
}

/// What a script is for, as `--use` takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum ScriptUsed {
    /// It drives devices and the session
    #[default]
    Program,
    /// It makes tracks from tracks
    Analysis,
    /// It decodes the bytes of a bus
    Decoder,
}

impl From<ScriptUsed> for sw_script_api::ScriptUse {
    fn from(used_as: ScriptUsed) -> Self {
        match used_as {
            ScriptUsed::Program => Self::Program,
            ScriptUsed::Analysis => Self::Analysis,
            ScriptUsed::Decoder => Self::Decoder,
        }
    }
}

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
        commands.use_scripts(Arc::new(Processes::beside_the_app(Arc::new(Rhai))), ScriptsSettings::default());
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

    /// Starts the script on the demo at `revision`: the run and its events.
    async fn run(&self, revision: ScriptRevision) -> Result<(ScriptRunId, ItemStream<ScriptRunEventOwned>), ExitError> {
        let spec = ScriptRunSpec { script: self.script, revision, on: ScriptRunOn::Demo, seen: None };
        let run = self.served().scripts().run(&person(), spec).await.map_err(refused)?;
        let ((), events) = self.served().scripts().follow(&person(), run).await.map_err(refused)?.map_err(refused)?;
        Ok((run, events))
    }
}

/// `scopewright script check`: the findings, then the commands the script calls.
async fn check(text: String, used_as: ScriptUsed, output: &mut Output<'_>) -> Result<ExitCode, ExitError> {
    let bench = Bench::open(text, used_as.into()).await?;
    let (report, sound) = bench.report(output).await?;
    if output.json {
        calls_as_events(&report, output)?;
        output.event(&json!({ "event": "checked", "ok": sound, "more": report.more }))?;
    } else {
        calls_as_text(&report, used_as, output)?;
        let paint = Paint::stderr();
        output.note(if sound {
            paint.good("The script can run.")
        } else {
            paint.err("The script cannot run.")
        })?;
    }
    Ok(checked(sound))
}

/// The commands the script calls and the values it declares as safe, an event each.
fn calls_as_events(report: &CheckReportOwned, output: &mut Output<'_>) -> Result<(), ExitError> {
    for call in report.calls.iter() {
        let effects: Vec<&str> = call.effects.names().collect();
        let mut event = json!({ "event": "command", "path": call.path.as_ref().map(|path| path.as_str()), "effects": effects });
        place(&mut event, Some(call.at));
        output.event(&event)?;
    }
    for safe in report.safe.iter() {
        let mut event = json!({ "event": "safe", "path": safe.path.as_str(), "value": safe.value.as_str() });
        place(&mut event, Some(safe.at));
        output.event(&event)?;
    }
    Ok(())
}

/// The commands the script calls and the values it declares as safe, as a person reads them.
fn calls_as_text(report: &CheckReportOwned, used_as: ScriptUsed, output: &mut Output<'_>) -> Result<(), ExitError> {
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
    safe_as_text(report, output)?;
    if report.more {
        output.note("There is more than a check lists: fix or shorten the script and check it again.")?;
    }
    Ok(())
}

/// The values the script declares as safe, as a person reads them.
fn safe_as_text(report: &CheckReportOwned, output: &mut Output<'_>) -> Result<(), ExitError> {
    if !report.safe.is_empty() {
        output.note(
            "When it ends, Scopewright sets what it wrote of these (if it or the PC dies, a device that guards its outputs sets its own safe values, not these):",
        )?;
    }
    for safe in report.safe.iter() {
        output.note(format_args!("  {} to {}, line {}", Untrusted(&safe.path), Untrusted(&safe.value), safe.at.line))?;
    }
    Ok(())
}

fn checked(sound: bool) -> ExitCode {
    if sound { ExitCode::SUCCESS } else { Exit::BAD_ARGS.into() }
}

/// Why the run is asked to stop, or that it cannot be stopped.
type Stopping = Result<Asked, ExitError>;

/// Most that [Watch] tells: each reason to stop once, each stop refused once.
const STOPPINGS_MAX: usize = 4;

/// What the command waits for, whichever comes first.
enum Heard {
    Stopping(Stopping),
    /// The next event of the run; `None` after its end.
    Event(Option<Result<ScriptRunEventOwned, wire_weaver::call::Error>>),
}

#[cfg(unix)]
type Interrupts = tokio::signal::unix::Signal;
#[cfg(windows)]
type Interrupts = tokio::signal::windows::CtrlC;

/// Every Ctrl-C from now on: one listener for the whole run, so that none is missed between two.
#[cfg(unix)]
fn interrupts() -> std::io::Result<Interrupts> {
    tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())
}

/// Every Ctrl-C from now on.
#[cfg(windows)]
fn interrupts() -> std::io::Result<Interrupts> {
    tokio::signal::windows::ctrl_c()
}

/// Stops the run at a Ctrl-C and at the end of its time. It is a task of its own: the command writes the output, and
/// stands still for as long as nobody reads it.
struct Watch {
    commands: Commands,
    run: ScriptRunId,
    /// `None` when a Ctrl-C cannot be heard; it then ends the process by itself.
    interrupts: Option<Interrupts>,
    time: Option<Millis<u64>>,
    tell: mpsc::Sender<Stopping>,
}

impl Watch {
    async fn watch(mut self) {
        let time = self.time.take();
        let timed = async {
            match time {
                Some(time) => tokio::time::sleep(Duration::from(time)).await,
                None => core::future::pending().await,
            }
            Asked::Time
        };
        if or(self.interrupted(), timed).await == Asked::Time {
            self.stop(Asked::Time).await;
            self.interrupted().await;
        }
        self.stop(Asked::Interrupt).await;
        self.interrupted().await;
        // main may stand in a write nobody reads; the session is in RAM alone
        std::process::exit(INTERRUPTED.into());
    }

    async fn interrupted(&mut self) -> Asked {
        if let Some(interrupts) = &mut self.interrupts
            && interrupts.recv().await.is_some()
        {
            return Asked::Interrupt;
        }
        core::future::pending().await
    }

    async fn stop(&mut self, asked: Asked) {
        // told before the run ends of it; a command that is through hears no more
        self.tell.try_send(Ok(asked)).ok();
        if let Err(error) = self.commands.clone().served().scripts().stop(&person(), self.run).await {
            self.tell.try_send(Err(lost("the script could not be stopped", error))).ok();
        }
    }
}

/// `scopewright script test`: the script on the demo, its events as they come.
async fn test(text: String, time: Option<Millis<u64>>, output: &mut Output<'_>) -> Result<ExitCode, ExitError> {
    let bench = Bench::open(text, ScriptUse::Program).await?;
    let (report, sound) = bench.report(output).await?;
    if !sound {
        return Ok(checked(sound));
    }
    // from before the run on, so that no Ctrl-C of it is missed
    let interrupts = interrupts();
    let (run, events) = bench.run(report.revision).await?;
    let (tell, stoppings) = mpsc::channel(STOPPINGS_MAX);
    let unheard = interrupts.as_ref().err().map(ToString::to_string);
    let watch = Watch {
        commands: bench.commands.clone(),
        run,
        interrupts: interrupts.ok(),
        time,
        tell,
    };
    drop(tokio::spawn(watch.watch()));
    if let Some(why) = unheard {
        output.note(format_args!("Ctrl-C will not let on_end run: {why}"))?;
    }
    let told = hear(events, stoppings, output).await?;
    let ended = bench.served().scripts().status(&person(), run).await.map_err(|error| lost(UNKNOWN_END, error))?;
    told.end(&ended, output)
}

/// Tells the events of a run as they come, and that it was told to stop, until it ended.
async fn hear(
    mut events: ItemStream<ScriptRunEventOwned>,
    mut stoppings: mpsc::Receiver<Stopping>,
    output: &mut Output<'_>,
) -> Result<Told, ExitError> {
    let mut told = Told::default();
    loop {
        match next(&mut events, &mut stoppings).await {
            Heard::Stopping(stopping) => told.stopping(stopping, output)?,
            Heard::Event(Some(event)) => told.tell(event.map_err(|error| lost(UNKNOWN_END, error))?, output)?,
            Heard::Event(None) => break,
        }
    }
    // the run may end of a stop before that is heard
    while let Some(Some(stopping)) = poll_once(stoppings.next()).await {
        told.stopping(stopping, output)?;
    }
    Ok(told)
}

/// What comes next. The events come last: a script that prints without a pause must not keep a Ctrl-C waiting.
async fn next(events: &mut ItemStream<ScriptRunEventOwned>, stoppings: &mut mpsc::Receiver<Stopping>) -> Heard {
    let stopping = async {
        match stoppings.next().await {
            Some(stopping) => Heard::Stopping(stopping),
            None => core::future::pending().await,
        }
    };
    or(stopping, async { Heard::Event(events.next().await) }).await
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

/// What is said when the answers about a run stop.
const UNKNOWN_END: &str = "the script was started, and how it ended is not known";

/// A command about a script that was started refused: `what` it means for the run.
fn lost(what: &'static str, error: impl Error + Send + Sync + 'static) -> ExitError {
    Exit::FAILURE.error(what).with_source(error)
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
mod tests;
