//! A file opened into the session as a run of a tape (FILE-2): written once, then closed. It joins the gathering
//! tape, or starts a tape of its own, or joins the tape of a track it is placed onto and shows on that track's lane
//! over its own span, a layer over the runs there before (FILE-4). The run keeps its file's name.
//!
//! Writing a long file takes a while, so it happens outside the tapes: [Tapes::begin_file] begins the run,
//! the caller writes it through [FileRun::capture], and [Tapes::add_file] closes it and adds it to its tape.

use crate::run::{Run, RunKind};
use crate::tape_error::TapeError;
use crate::tapes::{Joins, Tapes};
use std::sync::Arc;
use sw_api_types::eventfull_core::TypedItemOwned;
use sw_api_types::{RunId, SessionTime, TapeRun, TrackId};
use sw_capture::eventfull_store::Store;
use sw_capture::{Capture, CaptureError, RunPlace};
use sw_items::tape::FILE_NAME_MAX;
use ww_api::prelude::MaxLen;

/// The run of a file being opened into the session, written while the tapes are free to change.
pub struct FileRun {
    capture: Capture,
    /// The store the run is in, to tell whether the session still writes to it.
    store: Arc<Store>,
    /// The file's name, which the run keeps.
    file: Option<MaxLen<String, FILE_NAME_MAX>>,
    /// The track of an earlier file it is a layer of: shown there over its own span alone (FILE-4).
    layer_of: Option<TrackId>,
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

    /// Makes the run a layer of track `track` of an earlier file, which the caller writes its samples on: once added,
    /// it shows there over its own span alone, the runs below showing around it (FILE-4).
    pub fn layer_of(&mut self, track: TrackId) {
        self.layer_of = Some(track);
    }

    /// Drops the run: it ends, aborted, and is hidden in its store.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store cannot end or hide it.
    pub fn abort(self) -> Result<(), CaptureError> {
        let id = self.capture.id();
        self.capture.abort("the file did not open")?;
        self.store.delete_run(id)?;
        Ok(())
    }
}

impl Tapes {
    /// Begins the run of a file opened into the session, which joins the tape `joins` names, its record holding
    /// `source`: what the file said of itself (FILE-6). [Self::add_file] adds it there once written.
    ///
    /// # Errors
    ///
    /// [TapeError::TooMany] or [TapeError::Full] when there is no room for it, [TapeError::Capture] when the store
    /// refuses the run.
    pub fn begin_file(&mut self, joins: &Joins, source: Option<TypedItemOwned>) -> Result<FileRun, TapeError> {
        self.room_for(joins)?;
        let capture = self.begin_run(source)?;
        Ok(FileRun {
            capture,
            store: self.captures().store().clone(),
            file: None,
            layer_of: None,
        })
    }

    /// Closes the run of a file, written from `start` to `end`, shows it over its tracks, and adds it to the tape
    /// `joins` names as a run of kind [RunKind::File]. The current run stays current, and a recording goes on.
    ///
    /// # Errors
    ///
    /// [TapeError::Moved] when another project opened since [Self::begin_file], [TapeError::TooMany] or
    /// [TapeError::Full] when there is no room for it: the run is dropped then. [TapeError::Capture] when it does not
    /// close or cannot be shown.
    pub fn add_file(&mut self, run: FileRun, joins: Joins, (start, end): (SessionTime, SessionTime)) -> Result<TapeRun, TapeError> {
        let room = if Arc::ptr_eq(&run.store, self.captures().store()) {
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
        let FileRun { capture, file, layer_of, .. } = run;
        let id = capture.id();
        capture.close().map_err(TapeError::Capture)?;
        // Closed, the run shows only where a put names it.
        match layer_of {
            Some(track) => self.captures().show_over(id, track, (start.raw(), end.raw())),
            None => self.captures().show(id),
        }
        .map_err(TapeError::Capture)?;
        let place = RunPlace::own(self.captures().clock().key());
        let mut closed = Run::closed((id, place), RunKind::File, (start, Some(end)), None);
        closed.file = file;
        Ok(self.add_run(at, joins, closed))
    }

    /// Puts each copy of `copies`, a file run written anew, in the place of the run it names on its tape, and drops
    /// that run (FILE-10). A copy keeps the span and the file's name of the run it replaces, and shows as
    /// [Self::add_file] shows a run: over its own span on the track [FileRun::layer_of] names, else over every track
    /// it holds. Returns the copies' places, in the order given.
    ///
    /// # Errors
    ///
    /// [TapeError::Unknown] for a run named that the session does not hold or that no file wrote, [TapeError::Moved]
    /// when another project opened since [Self::begin_file]: no run is replaced then, and every copy is dropped.
    /// [TapeError::Capture] when a copy does not close or cannot be shown, or the store does not drop a run.
    pub fn replace_file_runs(&mut self, copies: Vec<(RunId, FileRun)>) -> Result<Vec<TapeRun>, TapeError> {
        let refused = copies.iter().find_map(|(old, new)| match self.run(*old) {
            _ if !Arc::ptr_eq(&new.store, self.captures().store()) => Some(TapeError::Moved),
            Some((_, held)) if held.kind() == RunKind::File => None,
            _ => Some(TapeError::Unknown),
        });
        if let Some(refused) = refused {
            for (_, new) in copies {
                if let Err(error) = new.abort() {
                    left(&error);
                }
            }
            return Err(refused);
        }
        copies.into_iter().map(|(old, new)| self.replace_checked(old, new)).collect()
    }

    /// Puts `new` in the place of file run `old`, which the session holds, as [Self::replace_file_runs] does.
    fn replace_checked(&mut self, old: RunId, new: FileRun) -> Result<TapeRun, TapeError> {
        let (at, nth) = self.locate(old).expect("checked by the caller");
        let (_, held) = self.run(old).expect("checked by the caller");
        let (start, end, file) = (held.start(), held.end, held.file.clone());
        let FileRun { capture, layer_of, .. } = new;
        let id = capture.id();
        capture.close().map_err(TapeError::Capture)?;
        match (layer_of, end) {
            (Some(track), Some(end)) => self.captures().show_over(id, track, (start.raw(), end.raw())),
            _ => self.captures().show(id),
        }
        .map_err(TapeError::Capture)?;
        let place = RunPlace::own(self.captures().clock().key());
        let mut copy = Run::closed((id, place), RunKind::File, (start, end), None);
        copy.file = file;
        let tape = self.tapes.get_mut(at).expect("located");
        let slot = tape.runs.get_mut(nth).expect("located");
        let dropped = core::mem::replace(slot, copy);
        tape.stored = false;
        let placed = TapeRun { tape: tape.id(), run: id };
        self.moved.tapes = true;
        dropped.drop_from(self.captures(), "the run was written anew").map_err(TapeError::Capture)?;
        Ok(placed)
    }

    /// Removes run `run` of a file from its tape and its lane (FILE-4); a tape left without runs goes with its item.
    ///
    /// # Errors
    ///
    /// [TapeError::Unknown] for a run the session does not hold or that no file wrote, [TapeError::Capture] when the
    /// store does not drop it.
    pub fn remove_file_run(&mut self, run: RunId) -> Result<(), TapeError> {
        match self.run(run) {
            Some((_, held)) if held.kind() == RunKind::File => self.drop_run(run),
            _ => Err(TapeError::Unknown),
        }
    }
}

/// The run of a refused file stays in its store, because of `error`.
fn left(error: &CaptureError) {
    logweaver_marks::warn!(
        name: "tape.file_left",
        "the run of a refused file stays in the store: {error}",
        error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
    );
}

#[cfg(test)]
mod tests {
    use crate::fixtures::{at, name, start};
    use crate::{Joins, RunKind, TapeError, Tapes};
    use sw_api_types::RunId;
    use sw_capture::Captures;

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(crate::fixtures::clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    #[test]
    fn a_file_joins_the_gathering_tape_closed_and_leaves_the_current_run() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Gathering, None).expect("begun");
        assert!(tapes.list().is_empty(), "listed only once written");
        let placed = tapes.add_file(run, Joins::Gathering, (at(10), at(30))).expect("added");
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
    fn a_file_of_its_own_starts_a_tape_that_gathers_nothing() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Own(None), None).expect("begun");
        let own = tapes.add_file(run, Joins::Own(Some(name("clip.wav"))), (at(10), at(30))).expect("added");
        let run = tapes.begin_file(&Joins::Gathering, None).expect("begun");
        let next = tapes.add_file(run, Joins::Gathering, (at(40), at(50))).expect("added");
        assert_ne!(own.tape, next.tape, "the next file goes to a gathering tape");
        let names: Vec<_> = tapes.list().iter().map(|tape| (tape.name().as_str(), tape.gathers())).collect();
        assert_eq!(names, [("clip.wav", false), ("tape-2", true)]);
    }

    #[test]
    fn a_file_run_aborted_leaves_no_tape() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Gathering, None).expect("begun");
        let id = run.capture.id();
        run.abort().expect("dropped");
        assert!(tapes.list().is_empty(), "no tape");
        let state = tapes.captures().store().project().state();
        assert!(state.runs.get(&id).is_some_and(|run| run.hidden), "the run is hidden");
    }

    #[test]
    fn a_file_run_written_anew_takes_the_place_of_the_old_one() {
        let mut tapes = tapes();
        let mut run = tapes.begin_file(&Joins::Gathering, None).expect("begun");
        run.name(ww_api::prelude::MaxLen::new("a.wav".to_owned()).expect("short"));
        let old = tapes.add_file(run, Joins::Gathering, (at(10), at(30))).expect("added").run;
        let run = tapes.begin_file(&Joins::Gathering, None).expect("begun");
        let next = tapes.add_file(run, Joins::Gathering, (at(40), at(50))).expect("added").run;
        let copy = tapes.begin_file(&Joins::Gathering, None).expect("begun");
        let placed = tapes.replace_file_runs(vec![(old, copy)]).expect("replaced");
        let [placed] = placed.as_slice() else {
            panic!("one copy placed: {placed:?}")
        };
        let placed = placed.run;
        let tape = tapes.list().first().expect("one tape");
        let runs: Vec<_> = tape.runs().iter().map(|run| (run.id(), run.start(), run.end(), run.file())).collect();
        assert_eq!(
            runs,
            [(placed, at(10), Some(at(30)), Some("a.wav")), (next, at(40), Some(at(50)), None)],
            "in its place"
        );
        let state = tapes.captures().store().project().state();
        assert!(state.runs.get(&old).is_some_and(|run| run.hidden), "the old run is hidden");
    }

    #[test]
    fn copies_of_file_runs_replace_all_or_none() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Gathering, None).expect("begun");
        let kept = tapes.add_file(run, Joins::Gathering, (at(10), at(30))).expect("added").run;
        let copies =
            [kept, RunId { record: [9; 16], nonce: 9 }].map(|old| (old, tapes.begin_file(&Joins::Gathering, None).expect("begun")));
        let refused = tapes.replace_file_runs(copies.into());
        assert!(
            matches!(refused, Err(TapeError::Unknown)),
            "a run the session does not hold is refused: {refused:?}"
        );
        let runs: Vec<_> = tapes.list().iter().flat_map(|tape| tape.runs().iter().map(crate::Run::id)).collect();
        assert_eq!(runs, [kept], "the run held is kept");
        let state = tapes.captures().store().project().state();
        assert!(state.runs.get(&kept).is_some_and(|run| !run.hidden), "and shown");
    }

    #[test]
    fn a_file_written_into_a_store_left_behind_is_refused() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Gathering, None).expect("begun");
        tapes = super::tests::tapes();
        assert!(matches!(tapes.add_file(run, Joins::Gathering, (at(10), at(30))), Err(TapeError::Moved)), "refused");
        assert!(tapes.list().is_empty(), "no tape");
    }

    #[test]
    fn a_recording_goes_on_while_a_file_joins_its_tape() {
        let mut tapes = tapes();
        let recorded = start(&mut tapes, at(5)).expect("recording");
        let run = tapes.begin_file(&Joins::Gathering, None).expect("begun");
        let file = tapes.add_file(run, Joins::Gathering, (at(10), at(30))).expect("added");
        assert_eq!(tapes.recording().map(|(at, _)| at), Some(recorded), "the recording goes on");
        assert_eq!(file.tape, recorded.tape, "on the same tape");
        assert_ne!(file.run, recorded.run, "a run of its own");
        assert!(tapes.stop_recording(at(40)).is_some());
        assert_eq!(tapes.list().len(), 1, "one tape");
        assert_eq!(tapes.list().first().map(|tape| tape.runs().len()), Some(2), "of two runs");
    }
}
