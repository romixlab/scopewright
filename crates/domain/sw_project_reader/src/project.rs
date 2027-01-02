//! A project open to read, and its runs.

use crate::named::only;
use crate::{Entry, File, Grid, Lost, Named, Note, NoteKind, ProjectError, Table, Track, data};
use eventfull_core::ChainRef;
use eventfull_store::describe::track_def_id;
use eventfull_store::{Described, Store};
#[cfg(not(target_arch = "wasm32"))]
use eventfull_store::{ReadMode, RunReader};
use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};
use sw_api_types::RunId;
use sw_capture::{Captures, StoreNote, Tick, TrackNames};
use sw_describe::Describers;
use sw_session::Tapes;
use sw_session_clock::{Placement, is_estimated};
use ww_si::Nanos;
#[cfg(not(target_arch = "wasm32"))]
use ww_tape::piece::ChainEnd;

/// What a run that does not say what it holds is called.
const UNREAD: &str = "unreadable run";

/// A project open to read, as it was when it was opened.
#[derive(Clone)]
pub struct Project {
    shared: Arc<Shared>,
    runs: Vec<Run>,
    notes: Vec<Note>,
}

/// What every part of a project reads through.
pub(crate) struct Shared {
    captures: Captures,
    pub(crate) placement: Arc<Placement>,
    pub(crate) describers: Describers,
}

/// What wrote a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    /// A recording.
    Recording,
    /// Acts on hardware while nothing recorded.
    Bench,
    /// A file opened into the session.
    File,
    /// An analysis: a decoder, a script, a filter.
    Result,
}

/// A run of a project: one time axis with the tracks on it.
#[derive(Clone)]
pub struct Run {
    pub(crate) shared: Arc<Shared>,
    facts: Arc<Facts>,
}

struct Facts {
    id: RunId,
    name: String,
    kind: RunKind,
    tape: Option<String>,
    /// Where the times of the run are counted from: known for a run of a tape, else that of its first sample or event.
    origin: OnceLock<Tick>,
    is_open: bool,
}

impl core::fmt::Debug for Project {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Project")
            .field("runs", &self.runs)
            .field("notes", &self.notes)
            .finish_non_exhaustive()
    }
}

impl core::fmt::Debug for Run {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Facts { id, name, kind, tape, .. } = &*self.facts;
        f.debug_struct("Run")
            .field("id", id)
            .field("name", name)
            .field("kind", kind)
            .field("tape", tape)
            .finish_non_exhaustive()
    }
}

impl Shared {
    pub(crate) fn store(&self) -> &Arc<Store> {
        self.captures.store()
    }
}

impl Project {
    /// Opens the project at `path` to read it as it is now. Its index is read, no data; nothing is written or locked, and
    /// a program that writes it goes on. A file whose end was not written, or not copied, is told in [Self::notes].
    ///
    /// # Errors
    ///
    /// [ProjectError::Open] for a file that is not there or no project, [ProjectError::Tapes] when its recordings do not
    /// read.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(path: &std::path::Path) -> Result<Self, ProjectError> {
        // a clock whose tick 0 is that of UTC, so the time of a run is the time of the day too
        let clock = sw_session_clock::SessionClock::new([0; 16], Tick(0));
        let captures = Captures::open_still(path, clock)?;
        let mut project = Self::of(&Tapes::stored(captures, [0; 16])?)?;
        project.notes.extend(cut_off(path)?);
        Ok(project)
    }

    /// The project of `tapes` as it is now, which nothing is written into.
    ///
    /// # Errors
    ///
    /// As [Self::open].
    pub fn of(tapes: &Tapes) -> Result<Self, ProjectError> {
        let captures = tapes.captures().clone();
        let shared = Arc::new(Shared {
            placement: captures.placement(),
            captures,
            describers: sw_describers::describers(),
        });
        let mut facts = of_tapes(tapes, shared.store());
        let on_tapes = facts.iter().map(|facts| facts.id).collect();
        facts.extend(on_no_tape(shared.store(), &on_tapes));
        let run = |facts| Run { shared: Arc::clone(&shared), facts: Arc::new(facts) };
        let runs = facts.into_iter().map(run).collect();
        let notes = lost(shared.store());
        Ok(Self { shared, runs, notes })
    }

    /// Its runs: those of its recordings by time, then the results of analyses.
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// The run named `name`.
    ///
    /// # Errors
    ///
    /// [ProjectError::Name] when none or several have the name.
    pub fn run(&self, name: &str) -> Result<Run, ProjectError> {
        let all = self.runs.iter().enumerate().collect();
        let told = |(at, run): &(usize, &Run)| match run.tape() {
            Some(tape) if tape != name => format!("runs[{at}] of {tape:?}"),
            _ => format!("runs[{at}]"),
        };
        Ok(only(("run", name), all, |(_, run)| run.name(), told)?.1.clone())
    }

    /// What the file lost: parts that did not read when it was opened. Empty for a whole one.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// The tables, grids, pictures and files of its Data page, by path.
    ///
    /// # Errors
    ///
    /// [ProjectError::TooMuch] for more than [crate::ENTRIES_MAX].
    pub fn entries(&self) -> Result<Vec<Entry>, ProjectError> {
        data::entries(self.shared.store())
    }

    /// The entry at `path`.
    ///
    /// # Errors
    ///
    /// [ProjectError::Name] when nothing is there.
    pub fn entry(&self, path: &str) -> Result<Entry, ProjectError> {
        data::entry(self.shared.store(), path)
    }

    /// The table at `path`: `data/sweeps/gain`. No cell is read yet.
    ///
    /// # Errors
    ///
    /// [ProjectError::Name] when nothing is there, [ProjectError::Refused] for anything else there,
    /// [ProjectError::Dataset] when its description does not read.
    pub fn table(&self, path: &str) -> Result<Table, ProjectError> {
        Table::open(self.shared.store(), &self.shared.placement, path)
    }

    /// The grid at `path`. No cell is read yet.
    ///
    /// # Errors
    ///
    /// As [Self::table].
    pub fn grid(&self, path: &str) -> Result<Grid, ProjectError> {
        Grid::open(self.shared.store(), path)
    }

    /// The file at `path`: `files/bench.jpg`. No byte is read yet.
    ///
    /// # Errors
    ///
    /// [ProjectError::Name] when nothing is there, [ProjectError::Refused] for what is no file.
    // spirit-level: allow(near-duplicate-fns) one call each: a grid and a file are types that open themselves
    pub fn file(&self, path: &str) -> Result<File, ProjectError> {
        File::open(self.shared.store(), path)
    }
}

impl Run {
    /// Its id, the same in every copy of the project.
    pub fn id(&self) -> RunId {
        self.facts.id
    }

    /// Its name: of the file it was read from, else of its tape; of a result, that of its first track.
    pub fn name(&self) -> &str {
        &self.facts.name
    }

    /// What wrote it.
    pub fn kind(&self) -> RunKind {
        self.facts.kind
    }

    /// The name of the tape it is on; none for the result of an analysis.
    pub fn tape(&self) -> Option<&str> {
        self.facts.tape.as_deref()
    }

    /// Whether it is not finished: something still writes it, or its writer went away.
    pub fn is_open(&self) -> bool {
        self.facts.is_open
    }

    /// When it started, since 1970 in UTC; none where the project does not say.
    ///
    /// # Errors
    ///
    /// [ProjectError] when its definitions or its first samples do not read.
    pub fn started(&self) -> Result<Option<Nanos<i64>>, ProjectError> {
        let place = self.shared.captures.place_of(self.id())?;
        if place.is_none_or(|place| is_estimated(place.clock)) {
            return Ok(None);
        }
        Ok(Some(Nanos::new(self.origin()?.0)))
    }

    /// Its tracks, in the order they were added.
    ///
    /// # Errors
    ///
    /// [ProjectError::Store] when its definitions do not read.
    pub fn tracks(&self) -> Result<Vec<Track>, ProjectError> {
        let store = self.shared.store();
        let described = store.described(self.id())?;
        let lanes = self.shared.captures.lanes()?;
        let names = store.clock_names();
        let called = TrackNames::of(&described);
        let own: BTreeSet<_> = described.own_tracks().collect();
        let track = |def: &ww_tape::TrackDefOwned| {
            let id = track_def_id(def);
            let name = called.name(lanes.get(id), def);
            let clock = described.clocks.get(&def.clock.0.0).map(|clock| names.name(self.id(), clock.key()));
            Track::new(self.clone(), (id, def), name, clock)
        };
        Ok(described.tracks.values().filter(|def| !own.contains(&track_def_id(def))).map(track).collect())
    }

    /// What [Self::tracks] leaves out: the tracks in files that are not beside the project or do not read.
    ///
    /// # Errors
    ///
    /// As [Self::tracks].
    pub fn notes(&self) -> Result<Vec<Note>, ProjectError> {
        let text = self.lost()?.text();
        let note = |text| Note::new(NoteKind::Damage, format!("{text}: the run {:?} does not list them", self.name()));
        Ok(text.map(note).into_iter().collect())
    }

    /// The files of tracks whose definitions do not read.
    fn lost(&self) -> Result<Lost, ProjectError> {
        let store = self.shared.store();
        let (held, described) = (store.read_run(self.id())?, store.described(self.id())?);
        let is_lost = |chain: &ChainRef| matches!(chain, ChainRef::Stream(track) if described.track_by_id(*track).is_none());
        Ok(Lost {
            missing: held.missing.iter().filter(|chain| is_lost(chain)).count(),
            damaged: held.failed.iter().filter(|(chain, _)| is_lost(chain)).count(),
        })
    }

    /// The track named `name`.
    ///
    /// # Errors
    ///
    /// [ProjectError::Name] when none or several have the name, and what files of the run do not read; else as
    /// [Self::tracks].
    pub fn track(&self, name: &str) -> Result<Track, ProjectError> {
        let all = self.tracks()?.into_iter().enumerate().collect();
        let told = |(at, track): &(usize, Track)| {
            let dimensions: Vec<String> = track.dimensions().map(|(name, value)| format!("{name} {value}")).collect();
            format!("tracks[{at}] ({})", dimensions.join(", "))
        };
        match only(("track", name), all, |(_, track)| track.name(), told) {
            Ok((_, track)) => Ok(track),
            Err(named) => Err(Named { lost: self.lost()?, ..named }.into()),
        }
    }

    /// Where its times are counted from, on the clock of the project: its start, else its first sample or event.
    ///
    /// # Errors
    ///
    /// [ProjectError] when its first samples do not read.
    pub fn origin(&self) -> Result<Tick, ProjectError> {
        if let Some(origin) = self.facts.origin.get() {
            return Ok(*origin);
        }
        let mut first: Option<Tick> = None;
        for track in self.tracks()? {
            let at = track.first()?;
            first = first.into_iter().chain(at).min();
        }
        Ok(*self.facts.origin.get_or_init(|| first.unwrap_or_default()))
    }
}

/// The runs of `tapes`, tape by tape.
fn of_tapes(tapes: &Tapes, store: &Store) -> Vec<Facts> {
    let mut all = Vec::new();
    for tape in tapes.list() {
        let named = tape.name().as_str().to_owned();
        for run in tape.runs() {
            let kind = match run.kind() {
                sw_session::RunKind::Recording => RunKind::Recording,
                sw_session::RunKind::Bench => RunKind::Bench,
                sw_session::RunKind::File => RunKind::File,
            };
            all.push(Facts {
                id: run.id(),
                name: run.file().map_or_else(|| named.clone(), str::to_owned),
                kind,
                tape: Some(named.clone()),
                origin: OnceLock::from(Tick(run.start().raw())),
                is_open: run.is_written() || store.is_run_open(run.id()),
            });
        }
    }
    all
}

/// The runs of `store` on no tape: what analyses wrote. Those of tables and grids, and of late events, are read through
/// what they belong to.
fn on_no_tape(store: &Store, on_tapes: &BTreeSet<RunId>) -> Vec<Facts> {
    let of_paths = store.runs_of_paths();
    let state = store.project().state();
    let shown = sw_capture::runs_on_timeline(store, &state);
    let others = shown.filter(|id| !on_tapes.contains(id) && !of_paths.contains(id));
    let facts = |id: RunId| {
        let is_open = store.is_run_open(id);
        let name = match store.described(id) {
            Ok(described) if is_backfill(&described) => return None,
            Ok(described) => {
                let own: BTreeSet<_> = described.own_tracks().collect();
                described.tracks.values().find(|def| !own.contains(&track_def_id(def))).map(|def| def.label.clone())
            }
            // its tracks say why they do not read
            Err(_) => Some(UNREAD.to_owned()),
        };
        Some(Facts {
            id,
            name: name.or_else(|| is_open.then(String::new))?,
            kind: RunKind::Result,
            tape: None,
            origin: OnceLock::new(),
            is_open,
        })
    };
    others.filter_map(facts).collect()
}

fn is_backfill(run: &Described) -> bool {
    run.notes.iter().any(|note| matches!(note, StoreNote::Backfill { .. }))
}

/// The note of a project file at `path` that does not end as its writer ends one; none for a whole file.
#[cfg(not(target_arch = "wasm32"))]
fn cut_off(path: &std::path::Path) -> Result<Option<Note>, ProjectError> {
    // no run has this id: only how the file ends is read, by the index the store reads too
    let no_run = RunId { record: [0; 16], nonce: 0 };
    let file = RunReader::open(path, no_run, ReadMode::Prefix)?;
    let text = match file.events.end() {
        ChainEnd::Closed { .. } => return Ok(None),
        ChainEnd::TailCut => "the project goes on in a file that is not here",
        ChainEnd::Unclosed => {
            "the file has no end: it is still written, was not copied whole or its writer stopped, and lacks what came after"
        }
    };
    Ok(Some(Note::new(NoteKind::Unfinished, text)))
}

/// What of the project's own file did not read when it was opened.
fn lost(store: &Store) -> Vec<Note> {
    let mut notes = Vec::new();
    let mut tell = |count: usize, what: &str| {
        if count > 0 {
            notes.push(Note::new(NoteKind::Damage, format!("{count} {what}")));
        }
    };
    let entries = store.project().lost();
    if !entries.is_empty() {
        let missing = entries
            .missing
            .iter()
            .fold(0_u64, |sum, range| sum.saturating_add(range.end.saturating_sub(range.start)));
        let missing = usize::try_from(missing).unwrap_or(usize::MAX);
        let lost = missing.saturating_add(entries.refused.len()).max(entries.damage.len()).max(1);
        tell(lost, "entries of the project are lost: runs, names or files may be missing");
    }
    tell(store.project().holes().len(), "runs of the project do not read");
    tell(
        store.follow_damage().len(),
        "damaged part of the file, and all after it, did not read: it may still be copied",
    );
    tell(
        usize::try_from(store.follow_passed()).unwrap_or(usize::MAX),
        "entries of the file were passed over: they are not whole",
    );
    notes
}
