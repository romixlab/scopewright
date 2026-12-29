//! One tape of a session: a named group of runs (PLAT-8). Tape 1 gathers the session's runs: the bench's acts, the
//! recordings and the files opened. A run that starts a tape of its own, or an extract, makes another.

use crate::run::Run;
use sw_api_types::{EntryRef, RunId, SessionTime, TAPE_NAME_MAX, TapeId, TrackId};
use sw_capture::{ClockKey, TickSpan};
use ww_api::prelude::MaxLen;

/// Most runs of one tape: as many as a stored tape holds.
pub const RUNS_MAX: usize = sw_items::tape::RUNS_MAX;

/// A tape: its runs, oldest first, never none.
pub struct Tape {
    pub(crate) id: TapeId,
    pub(crate) name: MaxLen<String, TAPE_NAME_MAX>,
    pub(crate) runs: Vec<Run>,
    /// New runs join it.
    pub(crate) gathers: bool,
    /// The project's item that stores it, once stored.
    pub(crate) item: Option<EntryRef>,
    /// The item holds the tape as it is now.
    pub(crate) stored: bool,
}

impl core::fmt::Debug for Tape {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Tape")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("gathers", &self.gathers)
            .field("runs", &self.runs)
            .finish_non_exhaustive()
    }
}

impl Tape {
    /// A tape `id` named `name` without runs yet, not stored.
    pub(crate) fn new(id: TapeId, name: MaxLen<String, TAPE_NAME_MAX>, gathers: bool) -> Self {
        Self { id, name, runs: Vec::new(), gathers, item: None, stored: false }
    }

    /// The tape without its runs.
    pub(crate) fn shell(&self) -> Self {
        Self { runs: Vec::new(), name: self.name.clone(), ..*self }
    }

    /// Its id, which the project keeps.
    pub fn id(&self) -> TapeId {
        self.id
    }

    /// Its name: "tape-2", or the one given.
    pub fn name(&self) -> &MaxLen<String, TAPE_NAME_MAX> {
        &self.name
    }

    /// Its runs, oldest first.
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// Its run `run`.
    pub(crate) fn run(&self, run: RunId) -> Option<&Run> {
        self.runs.iter().find(|r| r.id() == run)
    }

    /// Whether new runs join it.
    pub fn gathers(&self) -> bool {
        self.gathers
    }

    /// When its first run began.
    ///
    /// # Panics
    ///
    /// When it has no run: the session drops a tape with its last run.
    pub fn start(&self) -> SessionTime {
        self.runs.iter().map(Run::start).min().expect("a tape has a run")
    }

    /// When its last run ended; `None` while one is written.
    pub fn end(&self) -> Option<SessionTime> {
        let mut last = None;
        for run in &self.runs {
            last = last.max(Some(run.end()?));
        }
        last
    }

    /// Whether the session writes one of its runs.
    pub fn is_written(&self) -> bool {
        self.runs.iter().any(Run::is_written)
    }

    /// The project's item that stores it, once stored.
    pub(crate) fn item(&self) -> Option<EntryRef> {
        self.item
    }

    /// Adds `run` in order of start; marks the tape changed.
    pub(crate) fn push(&mut self, run: Run) {
        let at = self.runs.partition_point(|r| r.start() <= run.start());
        self.runs.insert(at, run);
        self.stored = false;
    }
}

/// How a clip's run shows, and the run itself while an undo keeps it off the tapes.
pub(crate) struct ClipRun {
    /// The tracks it copied.
    pub(crate) tracks: Vec<TrackId>,
    /// What it shows over, on its own clock.
    pub(crate) over: (ClockKey, TickSpan),
    /// The run, while an undo keeps it off the tapes.
    pub(crate) off: Option<Run>,
}
