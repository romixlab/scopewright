//! A file opened into the session as a run of a tape (FILE-2): written once, then closed. It joins the gathering
//! tape, or starts a tape of its own.
//!
//! Writing a long file takes a while, so it happens outside the tapes: [Tapes::begin_file] begins the run,
//! the caller writes it through [FileRun::capture], and [Tapes::add_file] closes it and adds it to its tape.

use crate::run::{Run, RunKind};
use crate::tape_error::TapeError;
use crate::tapes::{Joins, Tapes};
use std::sync::Arc;
use sw_api_types::{SessionTime, TapeRun};
use sw_capture::eventfull_store::Store;
use sw_capture::{Capture, CaptureError, RunPlace};

/// The run of a file being opened into the session, written while the tapes are free to change.
pub struct FileRun {
    capture: Capture,
    /// The store the run is in, to tell whether the session still writes to it.
    store: Arc<Store>,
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
    /// Begins the run of a file opened into the session, which joins the tape `joins` names; [Self::add_file] adds
    /// it there once written.
    ///
    /// # Errors
    ///
    /// [TapeError::TooMany] or [TapeError::Full] when there is no room for it, [TapeError::Capture] when the store
    /// refuses the run.
    pub fn begin_file(&mut self, joins: &Joins) -> Result<FileRun, TapeError> {
        self.room_for(joins)?;
        let capture = self.begin_run()?;
        Ok(FileRun { capture, store: self.captures().store().clone() })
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
        let id = run.capture.id();
        run.capture.close().map_err(TapeError::Capture)?;
        // Closed, the run shows only where a put names it.
        self.captures().show(id).map_err(TapeError::Capture)?;
        let place = RunPlace::own(self.captures().clock().key());
        Ok(self.add_run(at, joins, Run::closed((id, place), RunKind::File, (start, Some(end)), None)))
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
    use sw_capture::Captures;

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(crate::fixtures::clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    #[test]
    fn a_file_joins_the_gathering_tape_closed_and_leaves_the_current_run() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Gathering).expect("begun");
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
        let run = tapes.begin_file(&Joins::Own(None)).expect("begun");
        let own = tapes.add_file(run, Joins::Own(Some(name("clip.wav"))), (at(10), at(30))).expect("added");
        let run = tapes.begin_file(&Joins::Gathering).expect("begun");
        let next = tapes.add_file(run, Joins::Gathering, (at(40), at(50))).expect("added");
        assert_ne!(own.tape, next.tape, "the next file goes to a gathering tape");
        let names: Vec<_> = tapes.list().iter().map(|tape| (tape.name().as_str(), tape.gathers())).collect();
        assert_eq!(names, [("clip.wav", false), ("tape-2", true)]);
    }

    #[test]
    fn a_file_run_aborted_leaves_no_tape() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Gathering).expect("begun");
        let id = run.capture.id();
        run.abort().expect("dropped");
        assert!(tapes.list().is_empty(), "no tape");
        let state = tapes.captures().store().project().state();
        assert!(state.runs.get(&id).is_some_and(|run| run.hidden), "the run is hidden");
    }

    #[test]
    fn a_file_written_into_a_store_left_behind_is_refused() {
        let mut tapes = tapes();
        let run = tapes.begin_file(&Joins::Gathering).expect("begun");
        tapes = super::tests::tapes();
        assert!(matches!(tapes.add_file(run, Joins::Gathering, (at(10), at(30))), Err(TapeError::Moved)), "refused");
        assert!(tapes.list().is_empty(), "no tape");
    }

    #[test]
    fn a_recording_goes_on_while_a_file_joins_its_tape() {
        let mut tapes = tapes();
        let recorded = start(&mut tapes, at(5)).expect("recording");
        let run = tapes.begin_file(&Joins::Gathering).expect("begun");
        let file = tapes.add_file(run, Joins::Gathering, (at(10), at(30))).expect("added");
        assert_eq!(tapes.recording().map(|(at, _)| at), Some(recorded), "the recording goes on");
        assert_eq!(file.tape, recorded.tape, "on the same tape");
        assert_ne!(file.run, recorded.run, "a run of its own");
        assert!(tapes.stop_recording(at(40)).is_some());
        assert_eq!(tapes.list().len(), 1, "one tape");
        assert_eq!(tapes.list().first().map(|tape| tape.runs().len()), Some(2), "of two runs");
    }
}
