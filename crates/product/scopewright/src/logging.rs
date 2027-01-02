//! The app's own log (PLAT-15): a logweaver project under the app's folder, and what libraries print on the console.
//!
//! Scopewright's crates log with the macros of `logweaver_marks`. What the libraries report through `tracing` and
//! `log` lands in the same run, through the bridges. `LOGWEAVER_LOG` selects what is recorded, as
//! `info,sw_commands=debug`; `RUST_LOG` selects what of `tracing` the console prints. Both are info without it.

mod left;

use exact_units::{Bytes, Secs};
use logweaver::files::Keep;
use logweaver::{Echo, FinishError, Logging, PassedWhy, StartError};
use logweaver_marks::{Filter, Level};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use sw_paths::Folders;
use tracing_subscriber::Layer as _;
use tracing_subscriber::layer::SubscriberExt as _;

/// How long a day's log is kept: 14 days after its last record.
const LOG_AGE_MAX: Secs<u64> = Secs::new(14 * 86_400);

/// Most bytes the log's files take together: the oldest go first.
const LOG_SIZE_MAX: Bytes<u64> = Bytes::new(512 << 20);

/// Most lines kept for a bug report.
const LINES_MAX: usize = 200;

/// Most bytes of a kept line: what follows is cut.
const LINE_BYTES_MAX: usize = 4096;

// spirit-level: allow(static-interior-mutability) the log is one per process, and so are its last lines
/// The last lines of the log of this process, info and above, for a bug report the person opens (PLAT-80).
static LAST: Mutex<Lines> = Mutex::new(Lines { whole: VecDeque::new(), partial: Vec::new() });

/// The last lines written, and the one that is not at its end yet.
#[derive(Debug, Default)]
struct Lines {
    whole: VecDeque<String>,
    partial: Vec<u8>,
}

impl Lines {
    fn write(&mut self, bytes: &[u8]) {
        for piece in bytes.split_inclusive(|byte| *byte == b'\n') {
            let (text, is_whole) = piece.strip_suffix(b"\n").map_or((piece, false), |text| (text, true));
            let room = LINE_BYTES_MAX.saturating_sub(self.partial.len());
            self.partial.extend(text.iter().take(room));
            if is_whole {
                if self.whole.len() >= LINES_MAX {
                    self.whole.pop_front();
                }
                self.whole.push_back(String::from_utf8_lossy(&self.partial).into_owned());
                self.partial.clear();
            }
        }
    }
}

/// Writes the log's text into [LAST].
struct ToLast;

impl std::io::Write for ToLast {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        LAST.lock().unwrap_or_else(PoisonError::into_inner).write(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The last lines of this process's log, oldest first, info and above; a text of a field that was not marked as fit to
/// show is hidden in them. None before [`Log::start`].
pub fn last_lines() -> Vec<String> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner).whole.iter().cloned().collect()
}

/// Why the app runs without its log.
#[derive(Debug)]
pub enum LogError {
    /// The system names no folder for the app's data.
    NoFolder,
    /// The folder of the logs cannot be made.
    Folder {
        /// The folder.
        path: PathBuf,
        /// What the system answered.
        error: std::io::Error,
    },
    /// Another subscriber or logger is installed in the process already.
    Bridge(Box<dyn core::error::Error + Send + Sync>),
    /// logweaver did not start.
    Start(StartError),
}

impl core::fmt::Display for LogError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NoFolder => f.write_str("the system names no folder for the app's data"),
            Self::Folder { path, error } => write!(f, "the folder {} cannot be made: {error}", path.display()),
            Self::Bridge(error) => write!(f, "another logger is installed: {error}"),
            // The bottom bar cuts a long text: the cause names the folder and the reason, so it comes first
            Self::Start(StartError::Store(cause)) => write!(f, "{cause}"),
            Self::Start(error) => {
                write!(f, "{error}")?;
                match core::error::Error::source(error) {
                    Some(cause) => write!(f, ": {cause}"),
                    None => Ok(()),
                }
            }
        }
    }
}

impl core::error::Error for LogError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::NoFolder => None,
            Self::Folder { error, .. } => Some(error),
            Self::Bridge(error) => Some(error.as_ref()),
            Self::Start(error) => Some(error),
        }
    }
}

/// The running log of the process; it ends with [`Log::finish`], or when it drops.
#[derive(Debug)]
pub struct Log {
    logging: Logging,
}

impl Log {
    /// Starts the log under `root`, the app's data folder: `logs/scopewright`, one file a day.
    ///
    /// A second window logs beside the first, in `logs/scopewright_1`. So does a run whose first project cannot be
    /// read or was begun by a release with another file format: [`Log::notices`]. The projects beside this run's are held to
    /// the same keep rule, and go whole.
    ///
    /// # Errors
    ///
    /// [LogError] when there is no folder to write to or logweaver does not start. The app runs without a log then.
    pub fn start(root: Option<PathBuf>) -> Result<Self, LogError> {
        let logs = Folders::under(root.ok_or(LogError::NoFolder)?).logs();
        std::fs::create_dir_all(&logs).map_err(|error| LogError::Folder { path: logs.clone(), error })?;
        let logging = logweaver::setup!(logs.join(crate::names::APP_ID))
            .default_filter(Filter::up_to(Level::Info))
            .keep(Keep {
                age_max: Some(LOG_AGE_MAX),
                bytes_max: Some(LOG_SIZE_MAX),
                ..Keep::default()
            })
            .echo(Echo::to(Level::Info, ToLast))
            .start()
            .map_err(LogError::Start)?;
        if let Some(own) = logging.path() {
            let rule = left::Rule { age_max: LOG_AGE_MAX, bytes_max: LOG_SIZE_MAX };
            left::clear(own, logging.passed_over(), rule, std::time::SystemTime::now());
        }
        Ok(Self { logging })
    }

    /// The project the log is written to.
    pub fn path(&self) -> Option<&Path> {
        self.logging.path()
    }

    /// What the window tells of the start: each log project that could not be read and was left, with the reason.
    ///
    /// A project of another release's file format is no failure and is not told; the log itself names it.
    pub fn notices(&self) -> Vec<String> {
        self.logging
            .passed_over()
            .iter()
            .filter(|passed| matches!(passed.why, PassedWhy::Unreadable(_)))
            .map(|passed| format!("This run logs into a new folder: {passed}"))
            .collect()
    }

    /// Writes what is left and closes the run.
    ///
    /// # Errors
    ///
    /// The first error the log met while the app ran, or the one that kept the run from closing.
    pub fn finish(self) -> Result<(), FinishError> {
        self.logging.finish().map(drop)
    }
}

/// Sends what libraries report through `tracing` to the console and the log, and what they report through `log` to
/// the log. Until [`Log::start`] nothing is recorded.
///
/// # Errors
///
/// [LogError::Bridge] when the process has a subscriber or a logger already.
pub fn install_bridges() -> Result<(), LogError> {
    let console = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let stack = tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_filter(console))
        .with(logweaver_tracing::layer_own_filter());
    tracing::subscriber::set_global_default(stack).map_err(|e| LogError::Bridge(e.into()))?;
    logweaver_log::init().map_err(|e| LogError::Bridge(e.into()))
}

#[cfg(test)]
mod tests {
    use super::{LINE_BYTES_MAX, LINES_MAX, Lines};

    #[test]
    fn the_last_lines_are_kept_whole_and_cut_at_the_limit() {
        let mut lines = Lines::default();
        lines.write(b"one\ntw");
        lines.write(b"o\n");
        assert_eq!(lines.whole, ["one", "two"]);
        lines.write(&vec![b'x'; LINE_BYTES_MAX + 1]);
        lines.write(b"x\n");
        assert_eq!(lines.whole.back().map(String::len), Some(LINE_BYTES_MAX));
        for _ in 0..LINES_MAX {
            lines.write(b"last\n");
        }
        assert_eq!((lines.whole.len(), lines.whole[0].as_str()), (LINES_MAX, "last"));
    }
}
