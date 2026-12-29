//! The tapes of a session (PLAT-8): each a named group of runs of the session's eventfull store. Tape 1 gathers them
//! all: the bench run that the first act opens when nothing records (Q5), the recordings, the files opened. A run may
//! start a tape of its own instead ([Joins::Own]), and [Tapes::extract] moves runs to a new tape.
//!
//! Each tape is a user item of its project once saved ([Tapes::store]); a project opened lists the tapes it stores
//! ([Tapes::stored]), their runs closed.

use crate::run::{Run, RunKind};
use crate::tape::{RUNS_MAX, Tape};
use crate::tape_error::{TapeError, TrackError};
use crate::unsaved::Unsaved;
use crate::who::{Doer, WhoTrack};
use crate::why::{Stopped, Stops};
use logweaver_marks::Text;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use sw_api_types::eventfull_core::TypedItemOwned;
use sw_api_types::{ActViewOwned, ActorId, RunId, SessionTime, TAPE_NAME_MAX, TapeId, TapeRun, TimeRange, TrackId, TrackRef};
use sw_capture::{ActorDefOwned, Capture, CaptureError, Captures};
use sw_items::i2c::I2cCallOwned;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Byte;

/// Most tapes a session holds at once: as many as `session.tapes.list` lists.
pub const TAPES_MAX: usize = sw_session_api::TAPES_MAX;

/// The names of the imports of files that write into a store now.
pub(crate) type Running = Arc<Mutex<BTreeSet<String>>>;

/// Which tape a new run joins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Joins {
    /// The tape that gathers the session's runs, tape 1; opened when there is none.
    Gathering,
    /// A new tape of its own, named "tape-N" without a name.
    Own(Option<MaxLen<String, TAPE_NAME_MAX>>),
    /// The tape of this id, such as the tape of a track a file is placed onto (FILE-4).
    Tape(TapeId),
}

/// Where an act went: the tape, the run, and the track of its actor's lane on that run's Who track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActRef {
    /// The tape and the run whose Who track holds the act.
    pub at: TapeRun,
    /// The actor's track on it.
    pub track: TrackId,
}

/// What changed of the tapes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TapesMoved {
    /// A tape or a run came or went, or a name or an end changed.
    pub tapes: bool,
    /// The recording started or stopped.
    pub recording: bool,
}

/// The tapes of one session, and the run being written.
pub struct Tapes {
    pub(crate) captures: Captures,
    /// Nonce of the next run: the session's own, so two sessions in one store never meet.
    next_nonce: u64,
    pub(crate) tapes: Vec<Tape>,
    /// The run a recording or an act goes to.
    pub(crate) current: Option<RunId>,
    /// When the running recording started.
    pub(crate) recording: Option<SessionTime>,
    /// The id of the next tape, which also names it.
    pub(crate) next_tape: u32,
    /// Actors named in the store.
    named: BTreeSet<ActorId>,
    /// What changed since [Tapes::take_moved].
    pub(crate) moved: TapesMoved,
    /// The entries of comments, markers and edits no save has sealed yet.
    pub(crate) unsaved: Option<Unsaved>,
    /// The last save sealed the tapes, but their file is not written: see [Self::hold_unsaved].
    unwritten: bool,
    /// Why each stretch this session recorded ended.
    pub(crate) stops: Stops,
    /// The runs of made tracks an undo took back, closed, for a redo (SCR-1).
    pub(crate) aside: Vec<Run>,
    /// The clips of this session, those an undo took off the tapes included (SCR-1).
    pub(crate) clips: std::collections::BTreeMap<RunId, crate::tape::ClipRun>,
    /// What scripts and agents added to the session ([Self::count_added], SCR-1).
    pub(crate) added: crate::added::Added,
    /// The tapes of the runs kept off the timeline, each with those alone ([crate::off]).
    pub(crate) off: Vec<Tape>,
    /// The imports that write into the store.
    pub(crate) running: Running,
}

impl core::fmt::Debug for Tapes {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Tapes")
            .field("tapes", &self.tapes)
            .field("current", &self.current)
            .finish_non_exhaustive()
    }
}

impl Tapes {
    /// No tapes yet; their runs go into `captures`, numbered from the session's `record`.
    pub fn new(captures: Captures, record: [u8; 16]) -> Self {
        let mut first = [0; 8];
        first.copy_from_slice(&record[..8]);
        Tapes {
            captures,
            next_nonce: u64::from_le_bytes(first),
            tapes: Vec::new(),
            current: None,
            recording: None,
            next_tape: 1,
            named: BTreeSet::new(),
            moved: TapesMoved::default(),
            unsaved: None,
            unwritten: false,
            stops: Stops::default(),
            aside: Vec::new(),
            clips: std::collections::BTreeMap::new(),
            added: crate::added::Added::default(),
            off: Vec::new(),
            running: Running::default(),
        }
    }

    /// The tapes `captures`' project stores, their runs closed; new runs are numbered from the session's `record`.
    ///
    /// # Errors
    ///
    /// [TapeError::TooMany] when the project stores more than [TAPES_MAX] tapes.
    pub fn stored(captures: Captures, record: [u8; 16]) -> Result<Self, TapeError> {
        let (tapes, off) = crate::stored::load(&captures)?;
        // This session may have written runs of the project already, from the nonces after its record's.
        let used = captures.store().project().state().runs.keys().map(|run| run.nonce).max();
        let mut session = Self::new(captures, record);
        if let Some(used) = used.filter(|used| *used >= session.next_nonce) {
            session.next_nonce = used.wrapping_add(1);
        }
        session.next_tape = tapes.iter().chain(&off).map(|tape| tape.id().0).max().unwrap_or(0).saturating_add(1);
        session.tapes = tapes;
        session.off = off;
        session.show_unshown();
        Ok(session)
    }

    /// Goes on from `before`, the same session's tapes in the store it leaves: the runs begun next take nonces none of
    /// its runs had, as its unsaved results may come along, and what scripts and agents added stays counted. An edit
    /// made after the store's last cut can be undone here still, so the clips come along: an undo takes one off the tapes,
    /// and a redo brings back one that was off them already.
    pub fn go_on_from(&mut self, before: &mut Self) {
        self.next_nonce = self.next_nonce.max(before.next_nonce);
        self.clips = core::mem::take(&mut before.clips);
        self.added = core::mem::take(&mut before.added);
    }

    /// The tapes read again from a project another process writes ([Captures::open_read]), as it has them now.
    ///
    /// # Errors
    ///
    /// [TapeError::TooMany] when the project stores more than [TAPES_MAX] tapes; the tapes before stay.
    pub fn reread(&mut self) -> Result<(), TapeError> {
        (self.tapes, self.off) = crate::stored::load(&self.captures)?;
        Ok(())
    }

    /// Puts each tape changed since the last call as its item of the project. Its comments, markers and edits are in
    /// the project already: from here on they count as saved.
    ///
    /// # Errors
    ///
    /// [TapeError] when an item cannot be encoded or the project refuses it; the tapes put before it stay put.
    pub fn store(&mut self) -> Result<(), TapeError> {
        self.put_tapes()?;
        self.unsaved = None;
        Ok(())
    }

    /// Holds the tapes as unsaved whatever [Self::store] sealed, or lets go of that: a page has the file of a save
    /// written only later, or never.
    pub fn hold_unsaved(&mut self, held: bool) {
        self.unwritten = held;
    }

    /// Whether a tape changed, or a comment or marker was edited, since [Self::store], or [Self::hold_unsaved] holds.
    pub fn unstored(&self) -> bool {
        self.unwritten || self.unsaved.is_some() || self.tapes.iter().any(|tape| !tape.stored) || self.off_unstored()
    }

    /// Closes every run still written, ending it at `now`; the next act opens a new bench run.
    ///
    /// # Errors
    ///
    /// [TapeError::Recording] while a recording runs, nothing closed. [TapeError::Capture] when a run cannot be
    /// closed: the runs before it are.
    pub fn close_runs(&mut self, now: SessionTime) -> Result<(), TapeError> {
        self.close_runs_of(now, |_| true)
    }

    /// As [Self::close_runs], but the runs a caller still fills stay open ([Self::make_tracks], SCR-1).
    ///
    /// # Errors
    ///
    /// As [Self::close_runs].
    pub fn close_unfilled_runs(&mut self, now: SessionTime) -> Result<(), TapeError> {
        self.close_runs_of(now, |run| !run.is_filled())
    }

    fn close_runs_of(&mut self, now: SessionTime, closes: impl Fn(&Run) -> bool) -> Result<(), TapeError> {
        if self.recording.is_some() {
            return Err(TapeError::Recording);
        }
        self.current = None;
        for tape in &mut self.tapes {
            for run in tape.runs.iter_mut().filter(|run| closes(run)) {
                if run.close(now).map_err(TapeError::Capture)? {
                    tape.stored = false;
                    self.moved.tapes = true;
                }
            }
        }
        Ok(())
    }

    /// Seals what the open runs hold of the session's own tracks, so that it is in the store's files while the runs
    /// go on; a recording's tracks seal as they fill.
    ///
    /// # Errors
    ///
    /// [TapeError::Capture] when a chunk cannot be written; the runs before it are sealed.
    pub fn seal_runs(&mut self) -> Result<(), TapeError> {
        for run in self.tapes.iter_mut().flat_map(|tape| &mut tape.runs) {
            run.seal().map_err(TapeError::Capture)?;
        }
        Ok(())
    }

    /// Seals what the running recording's tracks hold, for a copy of the store made now: a page's download gets
    /// nothing later, unlike a file the recording goes on in.
    ///
    /// # Errors
    ///
    /// [TapeError::Capture] when a chunk cannot be written; the tracks before it are sealed.
    pub fn seal_recording(&self) -> Result<(), TapeError> {
        let mut runs = self.tapes.iter().flat_map(|tape| &tape.runs);
        runs.try_for_each(crate::Run::seal_recorders).map_err(TapeError::Capture)
    }

    /// The bytes the open runs hold in chunks not sealed yet, a recording's too: [Captures::held] counts a chunk only
    /// once it is sealed, and one takes up to 1 MiB before that.
    pub fn open_bytes(&self) -> Count<Byte, u64> {
        let runs = self.tapes.iter().flat_map(|tape| &tape.runs);
        Count::new(runs.map(Run::open_bytes).fold(0, u64::saturating_add))
    }

    /// The store the tapes are written to.
    pub fn captures(&self) -> &Captures {
        &self.captures
    }

    /// What changed since the last call.
    pub fn take_moved(&mut self) -> TapesMoved {
        std::mem::take(&mut self.moved)
    }

    /// Stops the recording at `now` and gives its tape and run; the next act opens a bench run. `None` when nothing
    /// records. An item that arrives later is not written. Each track still recorded shows from where its stream
    /// joined up to the stop, over what an earlier recording of it showed there (TL-261).
    ///
    /// # Panics
    ///
    /// When the recording's run is on no tape, which the session never lets happen.
    pub fn stop_recording(&mut self, now: SessionTime) -> Option<(&Tape, &Run)> {
        self.stop_recording_for(now, Stopped::Asked)
    }

    /// As [Self::stop_recording], because of `why`: each track recorded says so past `now` ([Self::why_stopped]).
    ///
    /// # Panics
    ///
    /// When the recording's run is on no tape, which the session never lets happen.
    pub fn stop_recording_for(&mut self, now: SessionTime, why: Stopped) -> Option<(&Tape, &Run)> {
        self.recording.take()?;
        let id = self.current.take().expect("a recording has its run");
        self.moved = TapesMoved { tapes: true, recording: true };
        let (at, _) = self.locate(id).expect("the recording's run is on a tape");
        let tape = self.tapes.get_mut(at).expect("located");
        tape.stored = false;
        let run = tape.runs.iter_mut().find(|run| run.id() == id).expect("located");
        run.end = Some(now);
        let ended = crate::run::end(core::mem::take(&mut run.live));
        if let Some(Err(error)) = run.capture.as_ref().map(Capture::seal) {
            not_shown(&error);
        }
        self.stops.note(id, &ended, (now, why));
        self.show_ended(id, ended, now);
        let tape = self.tapes.get(at).expect("located");
        Some((tape, tape.run(id).expect("located")))
    }

    /// The tape and run a recording runs on, and when the recording started.
    ///
    /// # Panics
    ///
    /// When the recording's run is on no tape, which the session never lets happen.
    pub fn recording(&self) -> Option<(TapeRun, SessionTime)> {
        let since = self.recording?;
        let run = self.current.expect("a recording has its run");
        Some((self.tape_run(run).expect("the recording's run is on a tape"), since))
    }

    /// Whether `run`, still written, may get more: a file's run, one a caller fills and one on no tape until they close, any other only
    /// while it is recorded. Its writer stays open after the stop, until the project is saved or closed.
    pub fn grows(&self, run: RunId) -> bool {
        match self.run(run) {
            Some((_, held)) if held.kind() != RunKind::File && !held.is_filled() => self.recording.is_some() && self.current == Some(run),
            _ => true,
        }
    }

    /// Names `tape` `name`.
    ///
    /// # Errors
    ///
    /// [TapeError::Unknown] for a tape not in the session.
    ///
    /// # Panics
    ///
    /// Never: the tape was found in the list.
    pub fn rename(&mut self, tape: TapeId, name: MaxLen<String, TAPE_NAME_MAX>) -> Result<(), TapeError> {
        let at = self.position(tape)?;
        let tape = self.tapes.get_mut(at).expect("an index of the list");
        let renamed = tape.name != name;
        tape.name = name;
        tape.stored &= !renamed;
        self.moved.tapes |= renamed;
        Ok(())
    }

    /// Removes `tape` from the session: its runs end and are hidden in the store, its item goes from the project, and
    /// a recording on it stops. Their bytes stay in the store until the project is compacted.
    ///
    /// # Errors
    ///
    /// [TapeError::Unknown] for a tape not in the session. [TapeError::Capture] when the store cannot end or hide a
    /// run or delete the item: the tape has left the session all the same.
    pub fn remove(&mut self, tape: TapeId) -> Result<(), TapeError> {
        let at = self.position(tape)?;
        let removed = self.tapes.remove(at);
        self.moved.tapes = true;
        if self.current.is_some_and(|current| removed.run(current).is_some()) {
            self.current = None;
            self.moved.recording |= self.recording.take().is_some();
        }
        let item = removed.item();
        // those kept off it go too, and with them the steps that would bring one back
        let runs: Vec<Run> = removed.runs.into_iter().chain(self.take_off(tape)).collect();
        self.take_back_shows(&runs.iter().map(Run::id).collect::<Vec<_>>());
        for run in runs {
            run.drop_from(&self.captures, "the tape was removed").map_err(TapeError::Capture)?;
        }
        match item {
            Some(item) => crate::item::delete(&self.captures, item).map_err(TapeError::Capture),
            None => Ok(()),
        }
    }

    /// Writes `act` of `doer` on the current run's Who track, opening a bench run when there is none.
    ///
    /// # Errors
    ///
    /// [TapeError] when a bench run cannot be opened or the act cannot be written.
    ///
    /// # Panics
    ///
    /// When the current run is on no tape, which the session never lets happen.
    pub fn record_act(&mut self, act: &ActViewOwned, doer: Doer<'_>) -> Result<ActRef, TapeError> {
        let _write = logweaver_marks::span!(
            "tape.record_act",
            path: str = Text::format(format_args!("{}", act.path.as_str())).as_str()
        );
        let at = self.bench_run(act.span.start)?;
        let run = self.run_mut(at.run);
        let capture = run.capture.as_mut().expect("the current run is written");
        let added = run
            .who
            .get_or_insert_with(WhoTrack::default)
            .push(capture, act, doer)
            .map_err(|e| TapeError::Track(TrackError::Who(e)))?;
        let track = run.who.as_ref().and_then(|who| who.lane(act.actor)).expect("the act's lane was added");
        if added {
            self.name_actor(act.actor, doer);
        }
        Ok(ActRef { at, track })
    }

    /// The current run, or a bench run opened at `start` on the gathering tape when there is none.
    pub(crate) fn bench_run(&mut self, start: SessionTime) -> Result<TapeRun, TapeError> {
        let run = if let Some(run) = self.current {
            run
        } else {
            let run = self.open_run(Joins::Gathering, RunKind::Bench, start)?;
            self.current = Some(run.run);
            run.run
        };
        Ok(self.tape_run(run).expect("the current run is on a tape"))
    }

    /// Names `actor` in the store, once.
    pub(crate) fn name_actor(&mut self, actor: ActorId, doer: Doer<'_>) {
        if self.named.insert(actor) {
            let def = ActorDefOwned { id: actor, name: doer.name.into(), kind: doer.kind };
            // An unnamed actor still has its lane and its entries; they then show its id.
            if self.captures.define_actor(def).is_err() {
                self.named.remove(&actor);
            }
        }
    }

    /// The acts of every run that overlap `range`, of `actor` when given, the first `limit` of them by start.
    pub fn acts(&self, range: TimeRange, actor: Option<ActorId>, limit: usize) -> Vec<ActViewOwned> {
        let mut acts = Vec::new();
        for run in self.tapes.iter().flat_map(|tape| &tape.runs) {
            acts.extend(run.acts(&self.captures, range, actor));
            if acts.len() >= limit {
                break;
            }
        }
        acts.truncate(limit);
        acts
    }

    /// The tapes, oldest first.
    pub fn list(&self) -> &[Tape] {
        &self.tapes
    }

    /// The tape `tape`.
    pub fn tape(&self, tape: TapeId) -> Option<&Tape> {
        self.tapes.iter().find(|t| t.id() == tape)
    }

    /// The run `run` and the tape it is on.
    pub fn run(&self, run: RunId) -> Option<(&Tape, &Run)> {
        self.tapes.iter().find_map(|tape| Some((tape, tape.run(run)?)))
    }

    /// The tape of the run `run`.
    pub(crate) fn tape_run(&self, run: RunId) -> Option<TapeRun> {
        self.run(run).map(|(tape, _)| TapeRun { tape: tape.id(), run })
    }

    /// The index of the tape of `run`, and of the run on it.
    pub(crate) fn locate(&self, run: RunId) -> Option<(usize, usize)> {
        self.tapes
            .iter()
            .enumerate()
            .find_map(|(at, tape)| Some((at, tape.runs.iter().position(|r| r.id() == run)?)))
    }

    /// The run `run`, which the session holds.
    /// Run `run` to write, beside the store it is written to.
    pub(crate) fn run_in_store(&mut self, run: RunId) -> (&mut Run, &Captures) {
        let (at, nth) = self.locate(run).expect("a run of the session");
        let run = self.tapes.get_mut(at).and_then(|tape| tape.runs.get_mut(nth)).expect("located");
        (run, &self.captures)
    }

    pub(crate) fn run_mut(&mut self, run: RunId) -> &mut Run {
        let (at, nth) = self.locate(run).expect("a run of the session");
        self.tapes.get_mut(at).and_then(|tape| tape.runs.get_mut(nth)).expect("located")
    }

    fn position(&self, tape: TapeId) -> Result<usize, TapeError> {
        self.tapes.iter().position(|t| t.id() == tape).ok_or(TapeError::Unknown)
    }

    /// A nonce for a run of the session that is no tape's, such as a spectrogram's (TL-10): no other run of the
    /// session takes it.
    pub fn take_nonce(&mut self) -> u64 {
        let nonce = self.next_nonce;
        self.next_nonce = self.next_nonce.wrapping_add(1);
        nonce
    }

    /// Begins a new run in the store, for a tape, its record holding `application`.
    pub(crate) fn begin_run(&mut self, application: Option<TypedItemOwned>) -> Result<Capture, TapeError> {
        let capture = self.captures.begin_holding(self.next_nonce, application).map_err(TapeError::Capture)?;
        self.next_nonce = self.next_nonce.wrapping_add(1);
        Ok(capture)
    }

    /// Opens a run of `kind` from `start` on the tape `joins` names; it is not the current run yet.
    pub(crate) fn open_run(&mut self, joins: Joins, kind: RunKind, start: SessionTime) -> Result<TapeRun, TapeError> {
        let at = self.room_for(&joins)?;
        let capture = self.begin_run(None)?;
        let run = Run::written((capture, self.captures.clock().key()), kind, start);
        Ok(self.add_run(at, joins, run))
    }

    /// Where a run `joins` goes: the index of the gathering tape or of the tape named, or `None` for a new tape.
    /// Refuses a tape named that the session does not hold, a tape that holds [RUNS_MAX] runs, or a new tape when the
    /// session holds [TAPES_MAX].
    pub(crate) fn room_for(&self, joins: &Joins) -> Result<Option<usize>, TapeError> {
        let gathering = match joins {
            Joins::Gathering => self.tapes.iter().position(Tape::gathers),
            Joins::Own(_) => None,
            Joins::Tape(id) => Some(self.tapes.iter().position(|tape| tape.id() == *id).ok_or(TapeError::Unknown)?),
        };
        match gathering {
            Some(at) if self.tapes.get(at).is_some_and(|tape| tape.runs.len() >= RUNS_MAX) => Err(TapeError::Full { max: RUNS_MAX }),
            Some(at) => Ok(Some(at)),
            None if self.tapes.len() >= TAPES_MAX => Err(TapeError::TooMany { max: TAPES_MAX }),
            None => Ok(None),
        }
    }

    /// Adds `run` to the tape at `at`, or to a new tape `joins` names when `None`, as [Self::room_for] found.
    pub(crate) fn add_run(&mut self, at: Option<usize>, joins: Joins, run: Run) -> TapeRun {
        let at = at.unwrap_or_else(|| {
            if let Some(tape) = self.gathering_off(&joins) {
                self.tapes.push(tape);
                return self.tapes.len() - 1;
            }
            let (name, gathers) = match joins {
                Joins::Gathering => (None, true),
                Joins::Own(name) => (name, false),
                // room_for found the tape, so this is never reached
                Joins::Tape(_) => (None, false),
            };
            let id = self.new_tape_id();
            let name = name.unwrap_or_else(|| default_name(id));
            self.tapes.push(Tape::new(id, name, gathers));
            self.tapes.len() - 1
        });
        let tape = self.tapes.get_mut(at).expect("an index of the list");
        let placed = TapeRun { tape: tape.id(), run: run.id() };
        tape.push(run);
        self.moved.tapes = true;
        placed
    }

    /// Ends the run `run` at `now` and closes its writer.
    pub(crate) fn close_run(&mut self, run: RunId, now: SessionTime) -> Result<(), TapeError> {
        let (at, _) = self.locate(run).expect("a run of the session");
        if self.run_mut(run).close(now).map_err(TapeError::Capture)? {
            self.tapes.get_mut(at).expect("located").stored = false;
            self.moved.tapes = true;
        }
        Ok(())
    }

    /// Drops the run `run` from the session and the store; a tape left without runs goes with its item.
    pub(crate) fn drop_run(&mut self, run: RunId) -> Result<(), TapeError> {
        let (at, nth) = self.locate(run).expect("a run of the session");
        let tape = self.tapes.get_mut(at).expect("located");
        let dropped = tape.runs.remove(nth);
        tape.stored = false;
        self.moved.tapes = true;
        if self.current == Some(run) {
            self.current = None;
        }
        let emptied = tape.runs.is_empty().then(|| self.tapes.remove(at));
        dropped.drop_from(&self.captures, "the run was dropped").map_err(TapeError::Capture)?;
        // the runs kept off it still need its item
        match emptied.filter(|tape| !self.keep_shell(tape)).and_then(|tape| tape.item()) {
            Some(item) => crate::item::delete(&self.captures, item).map_err(TapeError::Capture),
            None => Ok(()),
        }
    }

    /// The id of a new tape.
    pub(crate) fn new_tape_id(&mut self) -> TapeId {
        let id = TapeId(self.next_tape);
        self.next_tape = self.next_tape.saturating_add(1);
        id
    }
}

/// The name of tape `id` until one is given: "tape-2".
pub(crate) fn default_name(id: TapeId) -> MaxLen<String, TAPE_NAME_MAX> {
    MaxLen::new(format!("tape-{}", id.0)).expect("tape-N is shorter than TAPE_NAME_MAX")
}

/// A run is not sealed, not shown over a track, or its open put not taken back, because of `error`: its items stay
/// readable from memory, yet may have no lasting place or no lanes, or a lane may read as still recording.
pub(crate) fn not_shown(error: &CaptureError) {
    logweaver_marks::warn!(
        name: "tape.not_shown",
        "a run is not sealed or shown as it should: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

impl Tapes {
    /// Writes `call` on the track of the bus `bus` of the device of role `device` on the current run, opening a bench
    /// run when there is none.
    ///
    /// # Errors
    ///
    /// [TapeError] when a bench run cannot be opened or the call cannot be written.
    pub fn record_i2c(&mut self, call: &I2cCallOwned, device: &str, bus: &str) -> Result<TrackRef, TapeError> {
        let at = self.bench_run(sw_api_types::SessionTime::new(call.start))?;
        let run = self.run_mut(at.run);
        let capture = run.capture.as_mut().expect("the current run is written");
        let track = run.buses.push(capture, call, (device, bus)).map_err(|e| TapeError::Track(TrackError::Bus(e)))?;
        Ok(TrackRef { run: at.run, track })
    }
}
