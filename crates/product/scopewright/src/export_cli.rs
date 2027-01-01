//! `scopewright export` (FILE-21): a track of a project in a format of other programs, from the project's file without the
//! app, or from an open project through the running one.
//!
//! The data alone goes to the standard output; the progress, what the format loses and every other word go to the
//! standard error. A project's file is opened to read only. A text of a file or of the app is escaped for the terminal.

mod agent;
mod args;
mod names;
mod open_project;
mod output;
mod settings;
mod stored;
mod told;
mod wanted;

pub use args::ExportArgs;
pub use names::windows;
pub use settings::{ProjectArgs, ProjectSettings, project_settings};
pub use wanted::time;

use self::output::Output;
use self::told::Told;
use self::wanted::Wanted;
use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_settings::ExportsSettings;
use vc_ui::{Exit, ExitError};

/// The exit code of an export stopped with Ctrl-C, as a shell gives it for the signal.
const INTERRUPTED: u8 = 130;

/// Why a file such as a sound does not go to a pipe.
const FORWARD_ONLY: &str = "the format completes the head of its file at the end, which a pipe cannot take: give -o FILE";

/// How an export ended that did not fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    /// The file is written.
    Done,
    /// Ctrl-C stopped it: no file is left.
    Stopped,
}

/// Runs `scopewright export`, a file's formats set as `settings` say; an open project has its own.
pub fn run(args: &ExportArgs, settings: &ExportsSettings, out: &mut dyn Write, err: &mut dyn Write) -> Result<ExitCode, ExitError> {
    let (from, track) = named(args)?;
    // before the work: a wrong place to write to costs nothing
    let output = Output::of(args.output.as_deref())?;
    let wanted = Wanted::new(track, &args.format, (args.from, args.to));
    let told = Told::new(err);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        // Ctrl-C is heard on it, whatever the export does
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(|error| Exit::FAILURE.error("the export did not start").with_source(error))?;
    let ended = match from {
        Place::File(file) => {
            let stop = Arc::new(AtomicBool::new(false));
            let asked = Arc::clone(&stop);
            runtime.spawn(async move {
                if tokio::signal::ctrl_c().await.is_ok() {
                    asked.store(true, Ordering::Release);
                }
            });
            stored::export((Path::new(file), settings), &wanted, (&output, out), (&told, &stop))
        }
        Place::Project(name) => runtime.block_on(open_project::export((name, args.window), &wanted, (&output, out), &told)),
    };
    told.clear();
    Ok(match ended? {
        Ended::Done => ExitCode::SUCCESS,
        Ended::Stopped => ExitCode::from(INTERRUPTED),
    })
}

/// Where the track is.
enum Place<'a> {
    /// In the file of a project.
    File(&'a OsStr),
    /// In the project of this name, open in the app.
    Project(&'a str),
}

/// The project and the track that `args` name: with `--project` the only word is the track.
fn named(args: &ExportArgs) -> Result<(Place<'_>, &str), ExitError> {
    match (&args.project, args.file.as_deref(), args.track.as_deref()) {
        (Some(project), Some(track), None) => {
            let track = track.to_str().ok_or_else(|| Exit::BAD_ARGS.error("the TRACK is no Unicode text"))?;
            Ok((Place::Project(project), track))
        }
        (Some(_), Some(_), Some(_)) => Err(Exit::BAD_ARGS.error("give a FILE or --project NAME, not both")),
        (Some(_), None, _) => Err(Exit::BAD_ARGS.error("give the TRACK of the project")),
        (None, Some(file), Some(track)) => Ok((Place::File(file), track)),
        (None, Some(file), None) => Err(stored::ask_for_track(Path::new(file))),
        (None, None, _) => Err(Exit::BAD_ARGS.error("give the FILE of a project and a TRACK of it, or --project NAME and a TRACK")),
    }
}
