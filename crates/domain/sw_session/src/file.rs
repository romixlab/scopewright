//! A file opened into the session as a run of a tape (FILE-2): written once, then closed. It joins the gathering
//! tape, or starts a tape of its own, or joins the tape of a track it is placed onto and shows on that track's lane
//! over its own span, a layer over the runs there before (FILE-4). The run keeps its file's name.
//!
//! The run counts on a clock of its own from the file's first sample, set on the session's clock where the file
//! starts ([Captures::place_file](sw_capture::Captures::place_file)); a move sets it anew (FILE-13).
//!
//! Writing a long file takes a while, so it happens outside the tapes: [Tapes::begin_file] begins the run,
//! the caller writes it through [FileRun::capture], and [Tapes::add_file] closes it and adds it to its tape.

use crate::items::Editor;
use crate::run::{Run, RunKind};
use crate::tape_error::TapeError;
use crate::tapes::{Joins, Tapes};
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::eventfull_core::TypedItemOwned;
use sw_api_types::{EntryRef, RunId, SessionTime, TapeRun, TrackId};
use sw_capture::{Capture, CaptureError, Captures, ClockKey, Tick, TickSpan};
use sw_items::tape::{FILE_NAME_MAX, FileDate};
use sw_session_clock::RunPlace;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The run of a file being opened into the session, written while the tapes are free to change.
pub struct FileRun {
    pub(crate) capture: Capture,
    /// The clock it counts on: its own, or that of the run it copies (FILE-10).
    pub(crate) clock: ClockKey,
    /// Whether it set its clock's place, which it takes back when it is dropped; a copy's clock stays where it stood.
    placed: bool,
    /// The captures the run is in, to tell whether the session still writes to them.
    pub(crate) captures: Captures,
    /// The file's name, which the run keeps.
    file: Option<MaxLen<String, FILE_NAME_MAX>>,
    /// What dates the run where it stands, which it keeps.
    dated: Option<FileDate>,
    /// The track of an earlier file it is a layer of: shown there over its own span alone (FILE-4).
    layer_of: Option<TrackId>,
}

/// A closed run that another writer wrote on the session's store, a sound card's recording (DEV-19).
#[derive(Debug, Clone, Copy)]
pub struct Recorded<'a> {
    /// The run.
    pub run: RunId,
    /// The tracks it holds, each shown.
    pub tracks: &'a [TrackId],
    /// The clock it counts on.
    pub clock: ClockKey,
    /// What it was written over, on its clock.
    pub span: TickSpan,
}

impl core::fmt::Debug for FileRun {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FileRun").field("run", &self.capture.id()).finish_non_exhaustive()
    }
}

impl FileRun {
    /// The run, to write the file on.
    pub fn capture(&mut self) -> &mut Capture {
        &mut self.capture
    }

    /// Names the run by its file, `file`.
    pub fn name(&mut self, file: MaxLen<String, FILE_NAME_MAX>) {
        self.file = Some(file);
    }

    /// Dates the run by `dated`: it stands where the file says it was made (FILE-13).
    pub fn dated(&mut self, dated: FileDate) {
        self.dated = Some(dated);
    }

    /// Makes the run a layer of track `track` of an earlier file, which the caller writes its samples on: once added,
    /// it shows there over its own span alone, the runs below showing around it (FILE-4).
    pub fn layer_of(&mut self, track: TrackId) {
        self.layer_of = Some(track);
    }

    /// Drops the run: it ends, aborted, and is hidden in its store, the place it set its clock at taken back.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store cannot end or hide it.
    pub fn abort(self) -> Result<(), CaptureError> {
        let id = self.capture.id();
        self.capture.abort("the file did not open")?;
        self.captures.store().delete_run(id)?;
        if self.placed {
            self.captures.unplace_file(self.clock)?;
        }
        Ok(())
    }
}

impl Tapes {
    /// Begins the run of a file opened into the session, which joins the tape `joins` names, its record holding
    /// `source`: what the file said of itself (FILE-6). It counts on a clock of its own whose tick 0, where its first
    /// sample goes, stands at `at`. [Self::add_file] adds it there once written.
    ///
    /// # Errors
    ///
    /// [TapeError::TooMany] or [TapeError::Full] when there is no room for it, [TapeError::Capture] when the store
    /// refuses the run or the place.
    pub fn begin_file(&mut self, joins: &Joins, source: Option<TypedItemOwned>, at: SessionTime) -> Result<FileRun, TapeError> {
        self.room_for(joins)?;
        let nonce = self.take_nonce();
        let clock = self.captures().file_clock(nonce);
        self.captures().place_file(clock, Tick(at.raw())).map_err(TapeError::Capture)?;
        let capture = match self.captures().begin_file(nonce, clock, source) {
            Ok(capture) => capture,
            Err(error) => {
                if let Err(left) = self.captures().unplace_file(clock) {
                    self::left(&left);
                }
                return Err(TapeError::Capture(error));
            }
        };
        Ok(FileRun {
            capture,
            clock,
            placed: true,
            captures: self.captures().clone(),
            file: None,
            dated: None,
            layer_of: None,
        })
    }

    /// Closes the run of a file, written over `span` of its own clock, shows it over its tracks, and adds it to the
    /// tape `joins` names as a run of kind [RunKind::File]. The current run stays current, and a recording goes on.
    ///
    /// # Errors
    ///
    /// [TapeError::Moved] when another project opened since [Self::begin_file], [TapeError::TooMany] or
    /// [TapeError::Full] when there is no room for it: the run is dropped then. [TapeError::Capture] when it does not
    /// close or cannot be shown.
    pub fn add_file(&mut self, run: FileRun, joins: Joins, span: TickSpan) -> Result<TapeRun, TapeError> {
        let room = if Arc::ptr_eq(run.captures.store(), self.captures().store()) {
            self.room_for(&joins)
        } else {
            Err(TapeError::Moved)
        };
        let at = match room {
            Ok(at) => at,
            Err(refused) => {
                if let Err(error) = run.abort() {
                    left(&error);
                }
                return Err(refused);
            }
        };
        let FileRun { capture, clock, file, dated, layer_of, .. } = run;
        let id = capture.id();
        capture.close().map_err(TapeError::Capture)?;
        let mut closed = self.shown_file((id, clock), layer_of, span)?;
        closed.file = file;
        closed.date_by(dated, self.captures().session().wall_zero());
        Ok(self.add_run(at, joins, closed))
    }

    /// Adds the run `recorded` (a sound card's recording, DEV-19) to the tape `joins` names as a run of kind
    /// [RunKind::File] named `name`: it stands where its writer set its clock with
    /// [Captures::place_file](sw_capture::Captures::place_file), shows over its own span alone, so another recording of
    /// the card shows beside it (TL-281), and moves as a file's run does.
    ///
    /// # Errors
    ///
    /// [TapeError::TooMany] or [TapeError::Full] when there is no room for it, [TapeError::Capture] when its clock
    /// stands nowhere on the session's or the store refuses the put: the run stays in the store, on no tape.
    pub fn add_recorded(
        &mut self,
        recorded: Recorded<'_>,
        joins: Joins,
        name: Option<MaxLen<String, FILE_NAME_MAX>>,
    ) -> Result<TapeRun, TapeError> {
        // closed a moment ago, it may have been put on a tape of its own already ([Self::adopt])
        if let Some(placed) = self.tape_run(recorded.run) {
            return Ok(placed);
        }
        let room = self.room_for(&joins)?;
        let Recorded { run: id, tracks, clock, span } = recorded;
        let mut run = file_run(self.captures(), (id, clock), span)?;
        // its last mark stands at its end, which a span leaves out
        let shown = TickSpan::new(span.start(), Tick(span.end().0.saturating_add(1))).unwrap_or(span);
        self.captures().show_over(id, tracks, (clock, shown)).map_err(TapeError::Capture)?;
        run.file = name;
        Ok(self.add_run(room, joins, run))
    }

    /// Shows closed file run `id`, written over `span` of its own `clock`: over that span alone on track `layer_of`,
    /// else over every track it holds. The run as the tapes hold it, where its clock stands on the session's.
    fn shown_file(&self, (id, clock): (RunId, ClockKey), layer_of: Option<TrackId>, span: TickSpan) -> Result<Run, TapeError> {
        // Closed, the run shows only where a put names it.
        match layer_of {
            Some(track) => self.captures().show_over(id, &[track], (clock, span)),
            None => self.captures().show(id),
        }
        .map_err(TapeError::Capture)?;
        file_run(self.captures(), (id, clock), span)
    }

    /// Moves file runs `runs` as one group, the earliest to start at `start` and the others keeping their distance to
    /// it (FILE-13). Each run's clock is set anew on the session's: its bytes stay as written, and its tracks, layers
    /// and results move with it. The app moves them, so no undo takes it back: [Self::move_files] is the edit of an actor.
    ///
    /// # Errors
    ///
    /// [TapeError::Unknown] for a run the session does not hold; [TapeError::Unmovable] for a run of no file, or of a
    /// file opened before its run had a clock of its own; [TapeError::Capture] when the store refuses a place. Refused,
    /// no run moves.
    pub fn move_file_runs(&mut self, runs: &[RunId], start: SessionTime) -> Result<(), TapeError> {
        self.move_by((runs, start), |tapes, clock, at| tapes.captures().place_file(clock, at))
    }

    /// [Self::move_file_runs] as edits of `by`, an entry for each run, so an undo takes the move of a run back and the run is
    /// dated by its file again. Returns the entries.
    ///
    /// # Errors
    ///
    /// As [Self::move_file_runs].
    pub fn move_files(&mut self, by: Editor<'_>, (runs, start): (&[RunId], SessionTime)) -> Result<Vec<EntryRef>, TapeError> {
        let mut entries = Vec::with_capacity(runs.len());
        self.move_by((runs, start), |tapes, clock, at| {
            let call = tapes.captures().place_file_call(clock, at)?;
            let actor = tapes.writes_as(by);
            let entry = tapes.captures().store().call_as(actor, call)?;
            if let EntryRef::Project(entry) = entry {
                tapes.note_unsaved(entry);
            }
            entries.push(entry);
            tapes.captures().reread_places()
        })?;
        Ok(entries)
    }

    /// Moves `runs` as [Self::move_file_runs] says; `put` sets a clock on the session's with its tick 0 at a time.
    fn move_by(
        &mut self,
        (runs, start): (&[RunId], SessionTime),
        mut put: impl FnMut(&mut Self, ClockKey, Tick) -> Result<(), CaptureError>,
    ) -> Result<(), TapeError> {
        let mut moving = Vec::with_capacity(runs.len());
        for id in runs.iter().copied().collect::<BTreeSet<_>>() {
            let (_, run) = self.run(id).ok_or(TapeError::Unknown)?;
            let (clock, at) = (run.place().clock, run.start());
            if run.kind() != RunKind::File || !self.captures().is_file_clock(clock).map_err(|e| TapeError::Capture(e.into()))? {
                return Err(TapeError::Unmovable);
            }
            moving.push((id, clock, at));
        }
        let Some(first) = moving.iter().map(|&(_, _, at)| at).min() else {
            return Ok(());
        };
        let by = start.raw().saturating_sub(first.raw());
        for (n, &(_, clock, at)) in moving.iter().enumerate() {
            let placed = at.raw().checked_add(by).ok_or(CaptureError::Unplaced(clock));
            if let Err(error) = placed.and_then(|to| put(self, clock, Tick(to))) {
                self.put_back(moving.get(..n).unwrap_or_default());
                return Err(TapeError::Capture(error));
            }
        }
        let placement = self.captures().placement();
        let wall_zero = self.captures().session().wall_zero();
        for &(id, clock, _) in &moving {
            let at = placement.place(clock).ok_or(TapeError::Capture(CaptureError::Unplaced(clock)))?;
            let (tape, nth) = self.locate(id).expect("a run of the session");
            let tape = self.tapes.get_mut(tape).expect("located");
            tape.stored = false;
            let run = tape.runs.get_mut(nth).expect("located");
            run.move_to(RunPlace { clock, at }, wall_zero);
        }
        self.moved.tapes = true;
        Ok(())
    }

    /// Puts each file run where its clock stands on the session's now, after an entry that may have set it: an undo of a move.
    pub(crate) fn settle_places(&mut self) {
        if let Err(error) = self.captures().reread_places() {
            // the runs are listed where they stood, until the project is opened again
            left(&error);
            return;
        }
        let placement = self.captures().placement();
        let wall_zero = self.captures().session().wall_zero();
        for tape in &mut self.tapes {
            for run in tape.runs.iter_mut().filter(|run| run.kind() == RunKind::File) {
                let RunPlace { clock, at } = run.place();
                let Some(now) = placement.place(clock).filter(|now| *now != at) else {
                    continue;
                };
                run.move_to(RunPlace { clock, at: now }, wall_zero);
                tape.stored = false;
                self.moved.tapes = true;
            }
        }
    }

    /// Sets the clocks of `moved`, each with where its run started, back where they stood before a refused move.
    fn put_back(&self, moved: &[(RunId, ClockKey, SessionTime)]) {
        for &(_, clock, at) in moved {
            if let Err(error) = self.captures().place_file(clock, Tick(at.raw())) {
                logweaver_marks::warn!(
                    name: "tape.move_left",
                    "a run stays where a refused move put it: {error}",
                    error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
                );
            }
        }
    }
}

/// File run `id`, closed, written over `span` of its own `clock`, placed where that clock stands on the session's.
///
/// # Errors
///
/// [CaptureError::Unplaced] when the clock stands nowhere on the session's.
pub(crate) fn file_run(captures: &Captures, (id, clock): (RunId, ClockKey), span: TickSpan) -> Result<Run, TapeError> {
    let at = captures.placement().place(clock).ok_or(TapeError::Capture(CaptureError::Unplaced(clock)))?;
    let on_session = at.span_to_session(span);
    let time = |at: Tick| SessionTime::new(Nanos::new(at.0));
    let span = (time(on_session.start()), Some(time(on_session.end())));
    Ok(Run::closed((id, RunPlace { clock, at }), RunKind::File, span, None))
}

/// The run of a refused file stays in its store, because of `error`.
pub(crate) fn left(error: &CaptureError) {
    logweaver_marks::warn!(
        name: "tape.file_left",
        "the run of a refused file stays in the store: {error}",
        error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
    );
}

#[cfg(test)]
mod tests {
    use crate::fixtures::{at, doer, name, start};
    use crate::{Editor, FileRun, Joins, Recorded, RunKind, TapeError, Tapes};
    use sw_api_types::{ActorId, RunId, SessionTime};
    use sw_capture::{Captures, EventsTrack, Tick, TickSpan, TrackHints};
    use sw_items::tape::FileDate;
    use ww_api::prelude::MaxLen;

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(crate::fixtures::clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    /// The span of a file of `len` ns on its own clock.
    fn own(len: i64) -> TickSpan {
        TickSpan::new(Tick(0), Tick(len)).expect("a span")
    }

    /// Gives `run` a track, as each file that is read has: it names the clock by which a saved run is placed again.
    fn add_track(run: &mut FileRun) {
        let shape = EventsTrack {
            label: "text",
            dimensions: &[],
            item_crate: sw_items::ITEMS_VERSION,
            item_path: "Text",
            item_wire: sw_items::WIRE,
            spans: false,
        };
        let (_, writer) = run.capture().add_events(&shape, TrackHints::default()).expect("a track");
        drop(writer);
    }

    #[test]
    fn a_file_joins_the_gathering_tape_closed_and_leaves_the_current_run() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Gathering, None, at(10)).expect("begun");
        assert!(tapes.list().is_empty(), "listed only once written");
        let placed = tapes.add_file(run, Joins::Gathering, own(20)).expect("added");
        let tape = tapes.list().first().expect("one tape");
        assert_eq!((tape.id(), tape.name().as_str(), tape.gathers()), (placed.tape, "tape-1", true));
        let file = tape.run(placed.run).expect("its run");
        assert_eq!(file.kind(), RunKind::File);
        assert_eq!((file.start(), file.end()), (at(10), Some(at(30))), "from the file's start to its end");
        assert!(!file.is_written(), "its run is closed");
        assert!(tapes.current.is_none(), "it is not the current run");
        assert!(tapes.unstored(), "a save stores it");
    }

    #[test]
    fn a_run_recorded_elsewhere_joins_a_tape_placed_and_movable() {
        let mut tapes = tapes();
        let clock = tapes.captures().file_clock(9_001);
        let capture = tapes.captures().begin_file(9_001, clock, None).expect("begun");
        let id = capture.id();
        capture.close().expect("closed by its writer");
        let recorded = Recorded { run: id, tracks: &[], clock, span: own(20) };
        let refused = tapes.add_recorded(recorded, Joins::Own(None), None);
        assert!(matches!(refused, Err(TapeError::Capture(_))), "it stands nowhere yet: {refused:?}");
        tapes.captures().place_file(clock, Tick(10)).expect("placed by its writer");
        let placed = tapes.add_recorded(recorded, Joins::Own(None), MaxLen::new("UMC".to_owned()).ok()).expect("added");
        let file = tapes.list().first().and_then(|tape| tape.run(placed.run)).expect("its run");
        assert_eq!((file.kind(), file.start(), file.end()), (RunKind::File, at(10), Some(at(30))));
        assert_eq!(file.file.as_ref().map(|n| n.as_str()), Some("UMC"));
        tapes.move_file_runs(&[id], at(50)).expect("moves as a file's run");
        let file = tapes.list().first().and_then(|tape| tape.run(placed.run)).expect("its run");
        assert_eq!((file.start(), file.end()), (at(50), Some(at(70))));
    }

    #[test]
    fn a_file_of_its_own_starts_a_tape_that_gathers_nothing() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Own(None), None, at(10)).expect("begun");
        let clip = tapes.add_file(run, Joins::Own(Some(name("clip.wav"))), own(20)).expect("added");
        let run = tapes.begin_file(&Joins::Gathering, None, at(40)).expect("begun");
        let next = tapes.add_file(run, Joins::Gathering, own(10)).expect("added");
        assert_ne!(clip.tape, next.tape, "the next file goes to a gathering tape");
        let names: Vec<_> = tapes.list().iter().map(|tape| (tape.name().as_str(), tape.gathers())).collect();
        assert_eq!(names, [("clip.wav", false), ("tape-2", true)]);
    }

    #[test]
    fn a_file_run_aborted_leaves_no_tape() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Gathering, None, at(10)).expect("begun");
        let (id, clock) = (run.capture.id(), run.clock);
        assert!(tapes.captures().placement().place(clock).is_some(), "its clock placed");
        run.abort().expect("dropped");
        assert!(tapes.list().is_empty(), "no tape");
        assert_eq!(tapes.captures().placement().place(clock), None, "its clock's place taken back");
        let state = tapes.captures().store().project().state();
        assert!(state.runs.get(&id).is_some_and(|run| run.hidden), "the run is hidden");
    }

    #[test]
    fn a_file_written_into_a_store_left_behind_is_refused() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Gathering, None, at(10)).expect("begun");
        tapes = super::tests::tapes();
        assert!(matches!(tapes.add_file(run, Joins::Gathering, own(20)), Err(TapeError::Moved)), "refused");
        assert!(tapes.list().is_empty(), "no tape");
    }

    /// Each tape's runs with their spans on the session's clock.
    fn spans(tapes: &Tapes) -> Vec<(RunId, SessionTime, Option<SessionTime>)> {
        tapes
            .list()
            .iter()
            .flat_map(|tape| tape.runs().iter().map(|run| (run.id(), run.start(), run.end())))
            .collect()
    }

    #[test]
    fn a_file_run_keeps_its_date_until_it_moves() {
        let mut tapes = tapes();
        let mut run = tapes.begin_file(&Joins::Gathering, None, at(10)).expect("begun");
        run.name(ww_api::prelude::MaxLen::new("a.wav".to_owned()).expect("a short name"));
        run.dated(FileDate::Modified);
        let id = tapes.add_file(run, Joins::Gathering, own(20)).expect("added").run;
        tapes.store().expect("stored");
        let again = Tapes::stored(tapes.captures().clone(), [7; 16]).expect("read again");
        let dated = |tapes: &Tapes| tapes.run(id).and_then(|(_, run)| run.dated());
        assert_eq!(dated(&again), Some(FileDate::Modified), "a saved run keeps what dated it");
        tapes.move_file_runs(&[id], at(500)).expect("moved");
        assert_eq!(dated(&tapes), None, "a run moved by hand is dated no more");
        assert!(tapes.unstored(), "a save stores the move");
    }

    #[test]
    fn an_undo_of_a_move_brings_a_file_back_to_its_date() {
        let mut tapes = tapes();
        let mut run = tapes.begin_file(&Joins::Gathering, None, at(10)).expect("begun");
        add_track(&mut run);
        run.name(ww_api::prelude::MaxLen::new("a.mcap".to_owned()).expect("a short name"));
        run.dated(FileDate::Mcap);
        let id = tapes.add_file(run, Joins::Gathering, own(20)).expect("added").run;
        let by = Editor { actor: ActorId(7), doer: doer("agent-a"), now: at(0) };
        let told = |tapes: &Tapes| tapes.run(id).map(|(_, run)| (run.start(), run.dated(), run.own_date().map(|own| own.at.get())));
        assert_eq!(tapes.move_files(by, (&[id], at(500))).expect("moved").len(), 1, "one entry");
        assert_eq!(told(&tapes), Some((at(500), None, Some(10))), "moved, it still tells its own date");
        tapes.store().expect("stored");
        let again = Tapes::stored(tapes.captures().clone(), [7; 16]).expect("read again");
        assert_eq!(told(&again), Some((at(500), None, Some(10))), "a saved project keeps the date");
        tapes.undo(by).expect("undone");
        assert_eq!(told(&tapes), Some((at(10), Some(FileDate::Mcap), Some(10))), "back at its date, and dated by it");
        tapes.redo(by).expect("redone");
        assert_eq!(told(&tapes), Some((at(500), None, Some(10))));
    }

    #[test]
    fn file_runs_move_as_one_group() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Gathering, None, at(10)).expect("begun");
        let first = tapes.add_file(run, Joins::Gathering, own(20)).expect("added").run;
        let run = tapes.begin_file(&Joins::Gathering, None, at(100)).expect("begun");
        let next = tapes.add_file(run, Joins::Gathering, own(5)).expect("added").run;
        tapes.move_file_runs(&[next, first, next], at(1_000)).expect("moved");
        let moved = [(first, at(1_000), Some(at(1_020))), (next, at(1_090), Some(at(1_095)))];
        assert_eq!(spans(&tapes), moved, "the earliest at the start given, the other as far after it as before");
    }

    #[test]
    fn a_recording_stands_where_it_was_made() {
        let mut tapes = tapes();
        let recorded = start(&mut tapes, at(5)).expect("recording");
        assert!(tapes.stop_recording(at(40)).is_some());
        let refused = tapes.move_file_runs(&[recorded.run], at(1_000));
        assert!(matches!(refused, Err(TapeError::Unmovable)), "refused: {refused:?}");
        let unknown = tapes.move_file_runs(&[RunId { record: [9; 16], nonce: 9 }], at(1_000));
        assert!(matches!(unknown, Err(TapeError::Unknown)), "a run the session does not hold: {unknown:?}");
        assert_eq!(spans(&tapes), [(recorded.run, at(5), Some(at(40)))], "unmoved");
    }

    #[test]
    fn a_recording_goes_on_while_a_file_joins_its_tape() {
        let mut tapes = tapes();
        let recorded = start(&mut tapes, at(5)).expect("recording");
        let run = tapes.begin_file(&Joins::Gathering, None, at(10)).expect("begun");
        let file = tapes.add_file(run, Joins::Gathering, own(20)).expect("added");
        assert_eq!(tapes.recording().map(|(at, _)| at), Some(recorded), "the recording goes on");
        assert_eq!(file.tape, recorded.tape, "on the same tape");
        assert_ne!(file.run, recorded.run, "a run of its own");
        assert!(tapes.stop_recording(at(40)).is_some());
        assert_eq!(tapes.list().len(), 1, "one tape");
        assert_eq!(tapes.list().first().map(|tape| tape.runs().len()), Some(2), "of two runs");
    }
}
