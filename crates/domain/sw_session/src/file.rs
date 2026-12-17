//! A file opened into the session as a tape of its own (FILE-2): its run written once, then closed.
//!
//! Writing a long file takes a while, so it happens outside the tapes: [Tapes::begin_file] begins the run,
//! the caller writes it through [FileRun::capture], and [Tapes::add_file] closes it and lists the tape.

use crate::tape_error::TapeError;
use crate::tapes::{Tape, Tapes};
use std::sync::Arc;
use sw_api_types::{SessionTime, TAPE_NAME_MAX, TapeId};
use sw_capture::eventfull_store::Store;
use sw_capture::{Capture, CaptureError};
use ww_api::prelude::MaxLen;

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
    /// Begins the run of a file opened into the session; [Self::add_file] lists it as a tape once written.
    ///
    /// # Errors
    ///
    /// [TapeError::TooMany] when the session holds [TAPES_MAX](crate::TAPES_MAX), [TapeError::Capture] when the
    /// store refuses the run.
    pub fn begin_file(&mut self) -> Result<FileRun, TapeError> {
        self.room()?;
        let capture = self.begin_run()?;
        Ok(FileRun { capture, store: self.captures().store().clone() })
    }

    /// Closes the run of a file, written from `start` to `end`, shows it over its tracks, and lists it as a tape of
    /// kind [TapeKind::File](crate::TapeKind::File) named `name`. The current tape stays current, and a recording goes
    /// on.
    ///
    /// # Errors
    ///
    /// [TapeError::Moved] when another project opened since [Self::begin_file], [TapeError::TooMany] when the session
    /// holds [TAPES_MAX](crate::TAPES_MAX): the run is dropped then. [TapeError::Capture] when it does not close or
    /// cannot be shown.
    pub fn add_file(
        &mut self,
        run: FileRun,
        name: MaxLen<String, TAPE_NAME_MAX>,
        span: (SessionTime, SessionTime),
    ) -> Result<TapeId, TapeError> {
        let refused = if Arc::ptr_eq(&run.store, self.captures().store()) {
            self.room().err()
        } else {
            Some(TapeError::Moved)
        };
        if let Some(refused) = refused {
            if let Err(error) = run.abort() {
                left(&error);
            }
            return Err(refused);
        }
        let id = run.capture.id();
        run.capture.close().map_err(TapeError::Capture)?;
        // Closed, the run shows only where a put names it.
        self.captures().show(id).map_err(TapeError::Capture)?;
        let clock = self.captures().clock().key();
        self.push_closed(Tape::file((id, clock), name, span));
        Ok(id)
    }

    /// Refuses a new tape once the session holds [TAPES_MAX](crate::TAPES_MAX).
    fn room(&self) -> Result<(), TapeError> {
        if self.list().len() >= crate::TAPES_MAX {
            return Err(TapeError::TooMany { max: crate::TAPES_MAX });
        }
        Ok(())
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
    use crate::{TapeError, TapeKind, Tapes};
    use sw_capture::Captures;

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(crate::fixtures::clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    #[test]
    fn a_file_tape_is_closed_and_leaves_the_current_tape() {
        let mut tapes = tapes();
        let run = tapes.begin_file().expect("begun");
        assert!(tapes.list().is_empty(), "listed only once written");
        let id = tapes.add_file(run, name("clip.wav"), (at(10), at(30))).expect("added");
        let tape = tapes.list().first().expect("one tape");
        assert_eq!((tape.id(), tape.kind(), tape.name().as_str()), (id, TapeKind::File, "clip.wav"));
        assert_eq!((tape.start(), tape.end()), (at(10), Some(at(30))), "from the file's start to its end");
        assert!(!tape.is_written(), "its run is closed");
        assert!(tapes.current.is_none(), "it is not the current tape");
        assert!(tapes.unstored(), "a save stores it");
    }

    #[test]
    fn a_file_run_aborted_leaves_no_tape() {
        let mut tapes = tapes();
        let run = tapes.begin_file().expect("begun");
        let id = run.capture.id();
        run.abort().expect("dropped");
        assert!(tapes.list().is_empty(), "no tape");
        let state = tapes.captures().store().project().state();
        assert!(state.runs.get(&id).is_some_and(|run| run.hidden), "the run is hidden");
    }

    #[test]
    fn a_file_written_into_a_store_left_behind_is_refused() {
        let mut tapes = tapes();
        let run = tapes.begin_file().expect("begun");
        tapes = super::tests::tapes();
        assert!(matches!(tapes.add_file(run, name("clip.wav"), (at(10), at(30))), Err(TapeError::Moved)), "refused");
        assert!(tapes.list().is_empty(), "no tape");
    }

    #[test]
    fn a_recording_goes_on_while_a_file_opens() {
        let mut tapes = tapes();
        let recorded = start(&mut tapes, at(5)).expect("recording");
        let run = tapes.begin_file().expect("begun");
        let file = tapes.add_file(run, name("clip.wav"), (at(10), at(30))).expect("added");
        assert_eq!(tapes.recording().map(|(tape, _)| tape), Some(recorded), "the recording goes on");
        assert_ne!(file, recorded, "a tape of its own");
        let _ = tapes.stop_recording(at(40));
        assert_eq!(tapes.list().len(), 2, "both tapes");
    }
}
