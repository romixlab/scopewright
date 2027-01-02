//! Recordings on no tape (REC-24): runs the project holds that no tape lists, as a crash, a full disk or an app before
//! 0.49 left them. Which of these runs is a recording the caller tells: the results of analyses are on no tape by design.

use crate::stored;
use crate::tape_error::TapeError;
use crate::tapes::{Joins, Tapes};
use sw_api_types::{RunId, SessionTime, TAPE_NAME_MAX, TapeId, TrackId};
use sw_capture::{ClockKey, Tick, TickSpan};
use sw_items::tape::{FILE_NAME_MAX, TapeKind, TapeRun};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// A closed recording on no tape, as [Tapes::adopt] puts it on one.
#[derive(Debug, Clone)]
pub struct Adopted {
    /// Its run.
    pub run: RunId,
    /// How it is listed: a sound card's as a file's run, which can be moved.
    pub kind: TapeKind,
    /// The tracks it holds, each shown.
    pub tracks: Vec<TrackId>,
    /// The clock it counts on.
    pub clock: ClockKey,
    /// From its first item to the end of its last, on its clock.
    pub span: TickSpan,
    /// The name its run keeps, for one listed as a file's.
    pub file: Option<MaxLen<String, FILE_NAME_MAX>>,
}

impl Tapes {
    /// The closed runs the project holds and shows on no tape: recordings a crash left, and the results of analyses.
    /// What an import or an undo keeps off the timeline is not among them.
    ///
    /// # Errors
    ///
    /// [TapeError::Capture] when the store cannot be read.
    pub fn off_tapes(&self) -> Result<Vec<RunId>, TapeError> {
        let store = self.captures().store();
        let written = store.snapshot().map_err(|error| TapeError::Capture(error.into()))?.runs;
        let state = store.project().state();
        Ok(sw_capture::runs_on_timeline(store, &state)
            .filter(|id| !written.contains_key(id) && self.run(*id).is_none())
            .collect())
    }

    /// Puts `found` on a tape of its own named `name`, shown over its own span alone. It stands where its clock does; a
    /// sound card's whose clock stands nowhere starts at `now`.
    ///
    /// # Errors
    ///
    /// [TapeError::Unknown] for a run a tape lists, one still written, and one the project does not hold;
    /// [TapeError::TooMany] when the session holds [TAPES_MAX](crate::TAPES_MAX) tapes; [TapeError::Capture] when the
    /// store refuses.
    pub fn adopt(&mut self, found: Adopted, now: SessionTime, name: Option<MaxLen<String, TAPE_NAME_MAX>>) -> Result<TapeId, TapeError> {
        if !self.off_tapes()?.contains(&found.run) {
            return Err(TapeError::Unknown);
        }
        let joins = Joins::Own(name);
        let room = self.room_for(&joins)?;
        let Adopted { run: id, kind, tracks, clock, span, file } = found;
        let captures = self.captures();
        if kind == TapeKind::File && captures.placement().place(clock).is_none() {
            let zero = Tick(now.raw().saturating_sub(span.start().0));
            captures.place_file(clock, zero).map_err(TapeError::Capture)?;
        }
        // its last item stands at its end, which a span leaves out
        let shown = TickSpan::new(span.start(), Tick(span.end().0.saturating_add(1))).unwrap_or(span);
        // a crash left the put that showed it while it recorded, which has no end
        let put = captures.unshow(id).and_then(|()| captures.show_left(id, &tracks, (clock, shown)));
        put.map_err(TapeError::Capture)?;
        let listed = TapeRun {
            run: id,
            kind,
            start: Nanos::new(span.start().0),
            end: Some(Nanos::new(span.end().0)),
        };
        let state = captures.store().project().state();
        let mut run = stored::closed_run(captures, &state, &listed)?.ok_or(TapeError::Unknown)?;
        run.file = file;
        Ok(self.add_run(room, joins, run).tape)
    }
}

#[cfg(test)]
mod tests {
    use super::Adopted;
    use crate::fixtures::{at, clock, name};
    use crate::{RunKind, TapeError, Tapes};
    use sw_api_types::{RunId, SessionTime, TrackId};
    use sw_capture::{Captures, ClockKey, EventsTrack, Tick, TickSpan, TrackHints};
    use sw_items::tape::TapeKind;

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    /// A closed run on no tape, on a clock of its own that stands at `zero`, where it stands at all.
    fn left(tapes: &Tapes, nonce: u64, zero: Option<i64>) -> (RunId, ClockKey, TrackId) {
        let captures = tapes.captures();
        let own = captures.file_clock(nonce);
        let mut capture = captures.begin_file(nonce, own, None).expect("begun");
        let id = capture.id();
        let shape = EventsTrack {
            label: "text",
            dimensions: &[],
            item_crate: sw_items::ITEMS_VERSION,
            item_path: "Text",
            item_wire: sw_items::WIRE,
            spans: false,
        };
        // its track names its clock, as a recording's does
        let (track, writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
        drop(writer);
        assert!(!tapes.off_tapes().expect("read").contains(&id), "still written");
        capture.close().expect("closed");
        if let Some(zero) = zero {
            captures.place_file(own, Tick(zero)).expect("placed");
        }
        (id, own, track)
    }

    fn found((run, clock, track): (RunId, ClockKey, TrackId)) -> Adopted {
        let span = TickSpan::new(Tick(0), Tick(20)).expect("a span");
        Adopted {
            run,
            kind: TapeKind::File,
            tracks: vec![track],
            clock,
            span,
            file: None,
        }
    }

    /// The name of each tape with the spans of its runs.
    fn listed(tapes: &Tapes) -> Vec<(String, Vec<(RunKind, SessionTime, Option<SessionTime>)>)> {
        let runs = |tape: &crate::Tape| tape.runs().iter().map(|run| (run.kind(), run.start(), run.end())).collect();
        tapes.list().iter().map(|tape| (tape.name().as_str().to_owned(), runs(tape))).collect()
    }

    #[test]
    fn a_run_on_no_tape_gets_a_tape_of_its_own_where_it_was_recorded_and_a_save_keeps_it() {
        let mut tapes = tapes();
        let left = left(&tapes, 9_001, Some(10));
        assert_eq!(tapes.off_tapes().expect("read"), [left.0]);
        tapes.adopt(found(left), at(500), Some(name("UMC"))).expect("adopted");
        let there = [("UMC".to_owned(), vec![(RunKind::File, at(10), Some(at(30)))])];
        assert_eq!(listed(&tapes), there);
        assert!(tapes.off_tapes().expect("read").is_empty(), "no longer on no tape");
        assert!(tapes.unstored(), "a save stores the tape");
        let again = tapes.adopt(found(left), at(500), None);
        assert!(matches!(again, Err(TapeError::Unknown)), "it is on a tape: {again:?}");
        tapes.store().expect("stored");
        let opened = Tapes::stored(tapes.captures().clone(), [7; 16]).expect("read again");
        assert_eq!(listed(&opened), there);
    }

    #[test]
    fn a_sound_whose_time_nothing_tells_starts_now_and_can_be_moved() {
        let mut tapes = tapes();
        let left = left(&tapes, 9_001, None);
        tapes.adopt(found(left), at(500), Some(name("UMC"))).expect("adopted");
        assert_eq!(listed(&tapes), [("UMC".to_owned(), vec![(RunKind::File, at(500), Some(at(520)))])]);
        tapes.move_file_runs(&[left.0], at(50)).expect("moved");
        assert_eq!(listed(&tapes), [("UMC".to_owned(), vec![(RunKind::File, at(50), Some(at(70)))])]);
    }
}
