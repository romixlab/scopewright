//! A clip: a span of time copied onto a run and a tape of its own (SCR-1), as one entry of the actor who asked. An undo
//! takes the tape off the session and hides its run; a redo brings both back.

use crate::file::{file_run, left};
use crate::item::item as user_item;
use crate::items::{Editor, ItemError};
use crate::run::Run;
use crate::stored::{self, Parts};
use crate::tape::Tape;
use crate::tape_error::TapeError;
use crate::{FileRun, Joins, Tapes};
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api_types::eventfull_core::{CallOwned, EditItemsOwned, ItemEditOwned};
use sw_api_types::{EntryRef, RunId, TAPE_NAME_MAX, TapeRun, TrackId};
use sw_capture::{CaptureError, ClockKey, TickSpan};
use ww_api::prelude::MaxLen;

/// A clip added to the session, and the entry that added it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clip {
    /// Its tape and its run.
    pub at: TapeRun,
    /// The entry of the project track, which an undo takes back.
    pub entry: EntryRef,
}

/// How a clip's run shows, and the run itself while an undo keeps it off the tapes.
pub(crate) struct ClipRun {
    tracks: Vec<TrackId>,
    /// What it shows over, on its own clock.
    over: (ClockKey, TickSpan),
    off: Option<Run>,
}

impl Tapes {
    /// Closes `run`, which holds `tracks` over `span` of its own clock, and adds it on a new tape named `name`, as one
    /// entry of `by`. The clip shows on the lanes of its tracks over `span` alone.
    ///
    /// # Errors
    ///
    /// [ItemError::Tape] with [TapeError::Moved] when another project opened since [Self::begin_file],
    /// [TapeError::TooMany] when the session holds [TAPES_MAX](crate::TAPES_MAX) tapes, [TapeError::Capture] when the
    /// run does not close or cannot be shown. [ItemError::Store] when the project refuses. The run is dropped then.
    pub fn add_clip(
        &mut self,
        by: Editor<'_>,
        run: FileRun,
        name: MaxLen<String, TAPE_NAME_MAX>,
        tracks: Vec<TrackId>,
        span: TickSpan,
    ) -> Result<Clip, ItemError> {
        let room = if Arc::ptr_eq(run.captures.store(), self.captures().store()) {
            self.room_for(&Joins::Own(None))
        } else {
            Err(TapeError::Moved)
        };
        if let Err(refused) = room {
            if let Err(error) = run.abort() {
                left(&error);
            }
            return Err(ItemError::Tape(refused));
        }
        let FileRun { capture, clock, .. } = run;
        let id = capture.id();
        let closed = capture.close().map_err(|error| ItemError::Tape(TapeError::Capture(error)));
        let added = closed.and_then(|()| self.put_clip(by, id, name, ClipRun { tracks, over: (clock, span), off: None }));
        if added.is_err() {
            let captures = self.captures();
            if let Err(error) = captures.drop_run(id).and_then(|()| captures.unplace_file(clock)) {
                left(&error);
            }
        }
        added
    }

    /// Shows the closed run `id` as `clip` says, and puts its tape.
    fn put_clip(&mut self, by: Editor<'_>, id: RunId, name: MaxLen<String, TAPE_NAME_MAX>, clip: ClipRun) -> Result<Clip, ItemError> {
        let captured = |error| ItemError::Tape(TapeError::Capture(error));
        self.captures().show_over(id, &clip.tracks, clip.over).map_err(captured)?;
        let (clock, span) = clip.over;
        let run = file_run(self.captures(), (id, clock), span).map_err(ItemError::Tape)?;
        // an undo or a redo resyncs every tape with its item
        self.put_tapes().map_err(ItemError::Tape)?;
        let tape = self.new_tape_id();
        let new = stored::payload_of(Parts { id: tape, name: &name, gathers: false }, &[&run]).map_err(ItemError::Tape)?;
        let mut item = None;
        let entry = self.edit(by, |_, at| {
            let id = at.item_id(0).ok_or(ItemError::ItemIds)?;
            item = Some(id);
            Ok(CallOwned::EditItems(EditItemsOwned { edits: vec![ItemEditOwned::Put(user_item(id, new))] }))
        })?;
        let mut added = Tape::new(tape, name, false);
        added.push(run);
        added.item = item;
        added.stored = true;
        self.tapes.push(added);
        self.tapes.sort_by_key(Tape::start);
        self.moved.tapes = true;
        self.clips.insert(id, clip);
        Ok(Clip { at: TapeRun { tape, run: id }, entry })
    }

    /// Takes the clips left in `pool`, which no item lists, off the tapes, and hides them.
    pub(crate) fn take_off_clips(&mut self, pool: &mut BTreeMap<RunId, Run>) {
        let gone: Vec<RunId> = pool.keys().filter(|id| self.clips.contains_key(id)).copied().collect();
        for id in gone {
            let captures = self.captures();
            if let Err(error) = captures.unshow(id).and_then(|()| Ok(captures.store().delete_run(id)?)) {
                left(&error);
            }
            if let Some(clip) = self.clips.get_mut(&id) {
                clip.off = pool.remove(&id);
            }
        }
    }

    /// The clip `id` an item lists again, shown as before; `None` for a run that is no clip taken off.
    pub(crate) fn bring_back_clip(&mut self, id: RunId) -> Option<Run> {
        let clip = self.clips.get_mut(&id)?;
        let run = clip.off.take()?;
        let (tracks, over) = (clip.tracks.clone(), clip.over);
        let shown = self.captures().store().restore_run(id).map_err(CaptureError::from);
        if let Err(error) = shown.and_then(|()| self.captures().show_over(id, &tracks, over)) {
            left(&error);
        }
        Some(run)
    }
}

#[cfg(test)]
mod tests {
    use crate::fixtures::{at, clock, doer, name};
    use crate::items::Editor;
    use crate::{Joins, Tapes};
    use std::path::Path;
    use sw_api_types::ActorId;
    use sw_capture::{Captures, Tick, TickSpan};

    /// The session's record, the same in every store it goes on in.
    const RECORD: [u8; 16] = [1; 16];

    fn by() -> Editor<'static> {
        Editor { actor: ActorId(2), doer: doer("agent"), now: at(100) }
    }

    /// The session of `tapes` gone on in a copy at `path`, made without a cut of the piece.
    fn copied(mut tapes: Tapes, path: &Path) -> Tapes {
        let copy = tapes.captures().transfer(path, 1).expect("copied");
        let mut after = Tapes::stored(copy, RECORD).expect("the copy");
        after.go_on_from(&mut tapes);
        after
    }

    #[test]
    fn an_undo_and_a_redo_of_a_clip_go_on_in_the_next_store() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let captures = Captures::open(&dir.path().join("first.wwt"), 1, clock(RECORD)).expect("a project file");
        let mut tapes = Tapes::stored(captures, RECORD).expect("no tapes yet");
        let run = tapes.begin_file(&Joins::Own(None), None, at(10)).expect("begun");
        let span = TickSpan::new(Tick(0), Tick(20)).expect("a span");
        let clip = tapes.add_clip(by(), run, name("clip"), Vec::new(), span).expect("added");

        let mut tapes = copied(tapes, &dir.path().join("second.wwt"));
        assert_eq!(tapes.list().len(), 1, "the clip came along");
        tapes.undo(by()).expect("undone");
        assert!(tapes.list().is_empty(), "its run is left on no tape");

        let mut tapes = copied(tapes, &dir.path().join("third.wwt"));
        tapes.redo(by()).expect("redone");
        let runs: Vec<_> = tapes.list().iter().flat_map(|tape| tape.runs().iter().map(crate::Run::id)).collect();
        assert_eq!(runs, [clip.at.run], "the clip is back");
    }
}
