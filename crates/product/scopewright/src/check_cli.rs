//! `scopewright check FILE` (SCR-13): runs the checks of a project without a window and says which passed.
//!
//! The project itself is not touched: a check keeps what it finds in the project, so the command opens a copy of it in a
//! scratch folder, which goes at the end. The copy knows the scripts this PC knows. A script that came with the project and
//! that nobody here ran stays off here too, and its check does not pass, whatever result the project holds.
//!
//! The results go to the standard output, everything else to the standard error. A text of the project is escaped for the
//! terminal. Times count from the start of the first dated run, as `scopewright export` counts them.

use clap::ValueHint;
use core::error::Error;
use core::pin::pin;
use exact_units::Nanos;
use futures_lite::StreamExt as _;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{SessionTime, TimeRange};
use sw_api::sw_session_api::{History as _, ProjectPathOwned, Session as _, TapeInfoOwned, Tapes as _};
use sw_capture::project_file;
use sw_commands::{Commands, Limits, Served};
use sw_paths::Folders;
use sw_script_api::entries::Entries as _;
use sw_script_api::{CheckFoundOwned, CheckResultOwned, ChecksOwned, ScriptErrorOwned, Scripts as _};
use sw_script_process::Processes;
use sw_script_rhai::Rhai;
use sw_script_track::report::{self, CheckState};
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::ScriptsSettings;
use vc_ui::{Exit, ExitError, Paint, Untrusted};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// The exit code of a check stopped with Ctrl-C, as a shell gives it for the signal.
const INTERRUPTED: u8 = 130;
/// Which record the session would be of; it is never stored.
const RECORD: [u8; 16] = [0; 16];
/// The extension of a project's file.
const PROJECT: &str = "wwt";
/// The copy's name in the scratch folder.
const COPY: &str = "project.wwt";
/// The folder of what this PC keeps about scripts, in the app's own folder as in the scratch one.
const LIBRARY: &str = "library";
/// The extension of the lists in it.
const LIST: &str = "txt";
/// Most entries of that folder looked at.
const LISTS_MAX: usize = 1_024;
/// Deepest folder of a project's files copied: the copies of the projects it references have folders of their own.
const DEPTH_MAX: usize = 8;
/// What a check says whose script nobody ran on this PC.
const WAITS: &str = "waits for a first Run: its script came with the project, and nobody ran it on this PC";

/// What `check` takes.
#[derive(Debug, Default, PartialEq, Eq, clap::Args)]
pub struct CheckArgs {
    /// The project whose checks run; left out, the settings are checked
    #[arg(value_name = "FILE", value_hint = ValueHint::FilePath)]
    pub project: Option<PathBuf>,
    /// Run only the checks that lie within FROM..TO of the project's time, as 1s..2.5s
    #[arg(long, value_name = "FROM..TO", requires = "project", value_parser = span)]
    pub span: Option<Span>,
    /// Write one page of HTML with the results to FILE; one that is there is replaced
    #[arg(long, value_name = "FILE", requires = "project", value_hint = ValueHint::FilePath)]
    pub report: Option<PathBuf>,
    /// Print the results as one JSON object
    #[arg(long, requires = "project")]
    pub json: bool,
}

/// Runs `scopewright check` on the project `args` names. The code is that of the checks: 1 unless all of them passed. An
/// error is one of the command itself.
pub fn run(args: &CheckArgs, out: &mut dyn Write, err: &mut dyn Write) -> Result<ExitCode, ExitError> {
    let file = args.project.as_deref().ok_or_else(|| Exit::BAD_ARGS.error("give the FILE of a project"))?;
    if !file.is_file() {
        return Err(Exit::BAD_ARGS.error(format!("there is no file {}", shown(file))));
    }
    if let Some(page) = &args.report {
        writable(page, file)?;
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        // the signal is heard on it, however busy the checks are
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(|error| Exit::FAILURE.error("the checks did not start").with_source(error))?;
    let ended = runtime.block_on(checked(file, args.span));
    // a copy still under way after a Ctrl-C keeps nobody waiting
    runtime.shutdown_background();
    let Some(done) = ended? else {
        writeln!(err, "Stopped.").map_err(broken)?;
        return Ok(INTERRUPTED.into());
    };
    tell(&done, (args, file), out, err)?;
    Ok(if report::passed(&done.checks) {
        ExitCode::SUCCESS
    } else {
        Exit::FAILURE.into()
    })
}

/// Refuses to write the report over a folder or a project.
fn writable(page: &Path, project: &Path) -> Result<(), ExitError> {
    let is_same = || {
        page.canonicalize()
            .ok()
            .zip(project.canonicalize().ok())
            .is_some_and(|(page, project)| page == project)
    };
    let why = if page.is_dir() {
        "is a folder"
    } else if page.extension().is_some_and(|found| found.eq_ignore_ascii_case(PROJECT)) || is_same() {
        "is a project's file, which no report writes over"
    } else {
        return Ok(());
    };
    Err(Exit::BAD_ARGS.error(format!("{} {why}", shown(page))))
}

/// The checks at their end.
struct Done {
    /// Those asked for, their times counted from the project's start.
    checks: ChecksOwned,
    /// The names of the scripts that wait for a first Run.
    waiting: BTreeSet<String>,
}

/// Runs the checks of the project in `file` that lie in `span`; `None` when a Ctrl-C stopped them.
async fn checked(file: &Path, span: Option<Span>) -> Result<Option<Done>, ExitError> {
    // one listener for the whole run, so that no Ctrl-C is missed between two steps
    let mut interrupted = pin!(async {
        if tokio::signal::ctrl_c().await.is_err() {
            // it cannot be heard, and ends the process by itself
            core::future::pending::<()>().await;
        }
    });
    let scratch = Scratch::new()?;
    let bench = tokio::select! {
        biased;
        () = &mut interrupted => return Ok(None),
        opened = Bench::open(file, &scratch) => opened?,
    };
    let done = tokio::select! {
        biased;
        () = &mut interrupted => {
            // the process ends right after, so a run that does not hear it ends with its worker
            bench.served().scripts().entries().stop_all(&person()).await.map_err(refused)?;
            None
        }
        done = bench.check(span) => Some(done?),
    };
    // the files of the copy close before their folder goes
    bench.commands.quit();
    Ok(done)
}

/// A folder of this run alone, which goes with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self, ExitError> {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let folder = std::env::temp_dir().join(format!("scopewright-check-{}-{}", std::process::id(), since.as_nanos()));
        // refused when it is there: nobody else gets to choose what is in it
        create_private(&folder).map_err(not_copied)?;
        Ok(Self(folder))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // what stays is in the system's folder for such files
        let _left = fs::remove_dir_all(&self.0);
    }
}

/// Makes `folder` for this user alone: a project may be private, and the system's folder for scratch files is open to all.
#[cfg(unix)]
fn create_private(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    fs::DirBuilder::new().mode(0o700).create(folder)
}

/// Makes `folder`; the system's folder for scratch files is this user's own.
#[cfg(not(unix))]
fn create_private(folder: &Path) -> io::Result<()> {
    fs::create_dir(folder)
}

/// Copies the bytes of `from` to the new file `to`. It can be written also where `from` cannot: the checks keep there what
/// they find.
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    io::copy(&mut fs::File::open(from)?, &mut fs::File::create_new(to)?).map(drop)
}

/// Copies the project in `file` to `to`, and the files beside it.
fn copy_project(file: &Path, to: &Path) -> io::Result<()> {
    copy_file(file, to)?;
    let files = project_file::files_dir(file);
    if files.is_dir() {
        copy_folder(&files, &project_file::files_dir(to), DEPTH_MAX)?;
    }
    Ok(())
}

/// Copies the files of the folder `from` to `to`, and those of the folders in it down to `depth`.
fn copy_folder(from: &Path, to: &Path, depth: usize) -> io::Result<()> {
    let Some(deeper) = depth.checked_sub(1) else {
        return Err(io::Error::other(format!("{} lies too deep in the project's files", from.display())));
    };
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let place = to.join(entry.file_name());
        // follows a link: what the project reads there is copied
        if entry.path().is_dir() {
            copy_folder(&entry.path(), &place, deeper)?;
        } else {
            copy_file(&entry.path(), &place)?;
        }
    }
    Ok(())
}

/// Copies what this PC knows about scripts from the app's folder `app` to `scratch`. The lists there are read alone: this
/// command adds to none of them.
fn copy_lists(app: &Path, scratch: &Path) -> io::Result<()> {
    let to = scratch.join(LIBRARY);
    fs::create_dir(&to)?;
    let entries = match fs::read_dir(app.join(LIBRARY)) {
        Ok(entries) => entries,
        // no script was written or run here yet
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries.take(LISTS_MAX) {
        let path = entry?.path();
        if path.extension() == Some(OsStr::new(LIST))
            && let Some(name) = path.file_name()
        {
            copy_file(&path, &to.join(name))?;
        }
    }
    Ok(())
}

/// A session with the copy of the project.
struct Bench {
    commands: Commands,
}

impl Bench {
    async fn open(file: &Path, scratch: &Scratch) -> Result<Self, ExitError> {
        let copy = scratch.0.join(COPY);
        let (from, to, folder) = (file.to_owned(), copy.clone(), scratch.0.clone());
        let copied = tokio::task::spawn_blocking(move || {
            copy_project(&from, &to)?;
            match eframe::storage_dir(scopewright::APP_ID) {
                Some(app) => copy_lists(&app, &folder),
                None => Ok(()),
            }
        });
        copied.await.map_err(not_copied)?.map_err(not_copied)?;
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("person", Settings::default(), clock.now()).map_err(not_open)?;
        let folders = Folders::under(scratch.0.clone());
        let commands =
            Commands::on_files(Arc::new(actors), clock, Arc::new(Threads), folders, RECORD, Limits::default()).map_err(not_open)?;
        commands.use_scripts(Arc::new(Processes::beside_the_app(Arc::new(Rhai))), ScriptsSettings::default());
        let bench = Self { commands };
        let path = copy
            .to_str()
            .ok_or_else(|| Exit::FAILURE.error("the system's folder for scratch files has no UTF-8 path"))?;
        let path = ProjectPathOwned(MaxLen::new(path.to_owned()).map_err(not_open)?);
        let unread = |error| Exit::BAD_ARGS.error(format!("{} does not open as a project", shown(file))).with_source(error);
        bench.served().session().open(&person(), path).await.map_err(unread)?;
        Ok(bench)
    }

    fn served(&self) -> Served {
        self.commands.clone().served()
    }

    /// Runs the checks that lie in `span` to their end.
    async fn check(&self, span: Option<Span>) -> Result<Done, ExitError> {
        let served = self.served();
        let zero = zero(&served.session().tapes().list(&person()).await.map_err(refused)?);
        let found = served.scripts().entries().checks(&person()).await.map_err(refused)?;
        let span = match span.map(|span| whole(span, zero, &found)) {
            // nothing lies in it, so nothing has to run
            Some(None) => return Ok(Done { checks: none(), waiting: BTreeSet::new() }),
            Some(Some(span)) => Some(span),
            None => None,
        };
        let waiting = self.waiting().await?;
        let mut found = self.verified(span).await?;
        let asked: Vec<CheckResultOwned> = found
            .checks
            .iter()
            .filter(|check| span.is_none_or(|span| lies_in(check.range, span)))
            .cloned()
            .map(|check| told(check, zero, &waiting))
            .collect::<Result<_, _>>()?;
        let waiting = asked.iter().map(|check| check.name.to_string()).filter(|name| waiting.contains(name)).collect();
        found.checks = MaxLen::new(asked).map_err(refused)?;
        Ok(Done { checks: found, waiting })
    }

    /// The names of the scripts that wait for a first Run. A name is one script's in a project.
    async fn waiting(&self) -> Result<BTreeSet<String>, ExitError> {
        let scripts = self.served().scripts().list(&person()).await.map_err(refused)?;
        Ok(scripts.iter().filter(|script| script.waits).map(|script| script.name.to_string()).collect())
    }

    /// Runs the checks, and waits until none runs any more; what they found.
    async fn verified(&self, span: Option<TimeRange>) -> Result<ChecksOwned, ExitError> {
        let served = self.served();
        let (scripts, cx) = (served.scripts(), person());
        // from before the start on, so that the end of none is missed
        let opened = served.session().history().changes(&cx, None).await.map_err(refused)?;
        let ((), mut changes) = opened.map_err(refused)?;
        scripts.entries().verify(&cx, span).await.map_err(refused)?;
        loop {
            let found = scripts.entries().checks(&cx).await.map_err(refused)?;
            if found.running.get() == 0 {
                return Ok(found);
            }
            changes
                .next()
                .await
                .ok_or_else(|| Exit::FAILURE.error("the project closed before its checks ended"))?
                .map_err(refused)?;
        }
    }
}

/// The time that a project counts from: the start of its first dated run, else of its first run.
fn zero(tapes: &[TapeInfoOwned]) -> SessionTime {
    let runs = || tapes.iter().flat_map(|tape| tape.runs.iter());
    let dated = runs().filter(|run| run.dated.is_some()).map(|run| run.start).min();
    dated.or_else(|| runs().map(|run| run.start).min()).unwrap_or(SessionTime::new(Nanos::new(0)))
}

/// `span` on the session's clock, whose `zero` the project counts from. An end left out is where the first of `found` starts
/// or the last of them ends. `None` for a span that lies past all of them.
fn whole(span: Span, zero: SessionTime, found: &ChecksOwned) -> Option<TimeRange> {
    let on_session = |at: Nanos<i64>| SessionTime::new(Nanos::new(zero.raw().saturating_add(at.get())));
    let ranges = || found.checks.iter().map(|check| check.range);
    let (first, last) = (ranges().map(|range| range.start).min(), ranges().map(|range| range.end).max());
    let start = span.from.map(on_session).or(first).unwrap_or(zero);
    let end = span.to.map(on_session).or(last).unwrap_or(start);
    TimeRange::new(start, end).ok().filter(|span| span.start < span.end)
}

fn none() -> ChecksOwned {
    ChecksOwned { checks: MaxLen::default(), running: Count::new(0) }
}

fn lies_in(range: TimeRange, span: TimeRange) -> bool {
    span.start <= range.start && range.end <= span.end
}

/// `check` with its times counted from `zero`. One whose script is among those `waiting` did not run here: what the project
/// says it found is somebody else's word.
fn told(check: CheckResultOwned, zero: SessionTime, waiting: &BTreeSet<String>) -> Result<CheckResultOwned, ExitError> {
    let moved = |at: SessionTime| SessionTime::new(Nanos::new(at.raw().saturating_sub(zero.raw())));
    let range = TimeRange::new(moved(check.range.start), moved(check.range.end)).map_err(refused)?;
    if waiting.contains(check.name.as_str()) {
        let message = MaxLen::new(WAITS.to_owned()).map_err(refused)?;
        let found = CheckFoundOwned::Error(ScriptErrorOwned { at: None, message });
        return Ok(CheckResultOwned { range, found, is_stale: false, ..check });
    }
    let found = match check.found {
        CheckFoundOwned::Bad { count, first, value, limit } => CheckFoundOwned::Bad { count, first: moved(first), value, limit },
        found => found,
    };
    Ok(CheckResultOwned { range, found, ..check })
}

/// Tells what the checks found, and writes the report where one is asked for.
fn tell(done: &Done, (args, file): (&CheckArgs, &Path), out: &mut dyn Write, err: &mut dyn Write) -> Result<(), ExitError> {
    let project = file.file_stem().unwrap_or_default().to_string_lossy();
    if args.json {
        writeln!(out, "{}", report::json(&project, &done.checks)).map_err(broken)?;
    } else {
        lines(&done.checks, args.span.is_some(), out).map_err(broken)?;
    }
    if !done.waiting.is_empty() {
        let names: Vec<String> = done.waiting.iter().map(|name| Untrusted(name).to_string()).collect();
        let why = format!(
            "Scripts that came with the project do not run before a person ran them on this PC. Open the project in Scopewright, \
             read each and press Run once: {}",
            names.join(", ")
        );
        writeln!(err, "{why}").map_err(broken)?;
    }
    if let Some(path) = &args.report {
        let page = report::page(&project, &made(SystemTime::now()), &done.checks);
        fs::write(path, page).map_err(|error| Exit::FAILURE.error(format!("{} cannot be written", shown(path))).with_source(error))?;
        writeln!(err, "Report written to {}", shown(path)).map_err(broken)?;
    }
    Ok(())
}

/// One line for each of `checks`, then how many passed.
fn lines(checks: &ChecksOwned, is_span: bool, out: &mut dyn Write) -> io::Result<()> {
    let paint = Paint::stdout();
    for check in checks.checks.iter() {
        line(check, paint, out)?;
    }
    if checks.checks.is_empty() && is_span {
        return writeln!(out, "The project has no check in that span.");
    }
    writeln!(out, "{}", report::summary(checks))
}

/// The line of `check`: its state, its name and place, and what it found.
fn line(check: &CheckResultOwned, paint: Paint, out: &mut dyn Write) -> io::Result<()> {
    /// The longest word of a state.
    const WORD: usize = 7;
    let state = CheckState::of(check);
    let word = format!("{:WORD$}", state.word());
    let word = match state {
        CheckState::Ok => paint.good(&word),
        CheckState::Stale => paint.warn(&word),
        CheckState::Failed | CheckState::Error | CheckState::Nothing => paint.err(&word),
    };
    write!(out, "{word}  {}  {}", Untrusted(&check.name), Untrusted(&report::place_of(check)))?;
    if let Some((value, limit)) = report::broke(check) {
        write!(out, "  value {}, limit {}", Untrusted(value), Untrusted(limit))?;
    }
    let found = report::found(check);
    if !found.is_empty() {
        write!(out, "  {}", Untrusted(&found))?;
    }
    writeln!(out)
}

/// `now` as a report says it: `2026-10-14 18:20 UTC`.
fn made(now: SystemTime) -> String {
    const DAY: u64 = 86_400;
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let (days, rest) = (since / DAY, since % DAY);
    // Howard Hinnant's `civil_from_days`, for days after 1970
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 { (month + 3, 0) } else { (month - 9, 1) };
    let year = era * 400 + year + next;
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02} UTC", rest / 3_600, rest % 3_600 / 60)
}

fn shown(path: &Path) -> String {
    Untrusted(&path.to_string_lossy()).to_string()
}

fn person() -> CallContext {
    CallContext::local()
}

/// The scratch copy could not be made.
fn not_copied(error: impl Error + Send + Sync + 'static) -> ExitError {
    Exit::FAILURE
        .error("the project could not be copied to a scratch folder to check it there")
        .with_source(error)
}

/// The session of the command did not open.
fn not_open(error: impl Error + Send + Sync + 'static) -> ExitError {
    Exit::FAILURE.error("the session for the checks did not open").with_source(error)
}

/// A command of the session refused.
fn refused(error: impl Error + Send + Sync + 'static) -> ExitError {
    Exit::FAILURE.error("the checks could not run").with_source(error)
}

/// A stream that took no more text, such as a pipe whose reader left.
fn broken(error: io::Error) -> ExitError {
    Exit::FAILURE.error("the output could not be written").with_source(error)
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
    pub from: Option<Nanos<i64>>,
    /// Its end; `None` for the project's.
    pub to: Option<Nanos<i64>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use sw_api::sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_api::sw_api_types::{EntryRef, RunId, TrackId, TrackRef};

    fn at(seconds: i64) -> SessionTime {
        SessionTime::new(Nanos::new(seconds * 1_000_000_000))
    }

    /// A check of the script `rail` that passed, from second `start` to second `end`.
    fn check(start: i64, end: i64) -> CheckResultOwned {
        CheckResultOwned {
            entry: EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: 1 }),
            name: MaxLen::new("rail".to_owned()).expect("a short name"),
            track: TrackRef { run: RunId { record: [1; 16], nonce: 0 }, track: TrackId(1) },
            range: TimeRange::new(at(start), at(end)).expect("a range"),
            found: CheckFoundOwned::Ok,
            is_stale: false,
            lane: None,
        }
    }

    fn all(checks: Vec<CheckResultOwned>) -> ChecksOwned {
        ChecksOwned {
            checks: MaxLen::new(checks).expect("a few"),
            running: Count::new(0),
        }
    }

    #[test]
    fn a_result_that_came_with_an_unknown_script_is_no_pass() {
        let known = told(check(101, 102), at(100), &BTreeSet::new()).expect("told");
        assert_eq!((known.range.start, known.range.end), (at(1), at(2)), "counted from the project's start");
        assert!(report::passed(&all(vec![known])));
        let waiting = BTreeSet::from(["rail".to_owned()]);
        let foreign = told(check(101, 102), at(100), &waiting).expect("told");
        assert!(!report::passed(&all(vec![foreign.clone()])), "{foreign:?}");
        assert!(report::found(&foreign).contains("first Run"), "{foreign:?}");
    }

    #[test]
    fn an_end_left_out_is_that_of_the_checks() {
        let found = all(vec![check(-50, -40), check(-30, -20)]);
        let span = |text: &str| whole(span(text).expect("a span"), at(-60), &found);
        let to_end = span("25s..").expect("a span");
        assert_eq!((to_end.start, to_end.end), (at(-35), at(-20)));
        assert!(!lies_in(found.checks[0].range, to_end), "it starts before");
        assert!(lies_in(found.checks[1].range, to_end), "it ends with the span");
        let from_start = span("..25s").expect("a span");
        assert_eq!((from_start.start, from_start.end), (at(-50), at(-35)));
        assert_eq!(span("41s.."), None, "past the last check");
    }

    #[test]
    fn a_name_of_the_project_does_not_steer_the_terminal() {
        let name = MaxLen::new("a\u{1b}[2Jb".to_owned()).expect("a short name");
        let mut out = Vec::new();
        lines(&all(vec![CheckResultOwned { name, ..check(1, 2) }]), false, &mut out).expect("written");
        let out = String::from_utf8(out).expect("UTF-8");
        assert!(out.contains("a\\u{1b}[2Jb  1 s to 2 s"), "{out:?}");
        assert!(out.ends_with("1 of 1 check passed.\n"), "{out:?}");
    }

    #[test]
    fn a_report_says_its_date() {
        let after = |seconds| made(UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(after(0), "1970-01-01 00:00 UTC");
        assert_eq!(after(951_827_640), "2000-02-29 12:34 UTC");
        assert_eq!(after(1_798_761_599), "2026-12-31 23:59 UTC");
    }
}
