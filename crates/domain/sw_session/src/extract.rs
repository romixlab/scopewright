//! Extracting runs to a tape of their own (PLAT-8), as one entry of the actor who asked: the new tape's item put and
//! the items of the tapes they leave changed, so one undo takes it all back. After any entry that may change the
//! tapes' items, an undo, a redo or a revert, [Tapes::resync] puts each run on the tape whose item lists it.

use crate::item::item as user_item;
use crate::items::{ArgumentError, Editor, ItemError};
use crate::off;
use crate::run::Run;
use crate::stored::{self, Parts};
use crate::tape::Tape;
use crate::tape_error::TapeError;
use crate::tapes::{TAPES_MAX, Tapes, default_name};
use std::collections::{BTreeMap, BTreeSet};
use sw_api_types::eventfull_core::{CallOwned, DeleteItem, EditItemsOwned, ItemEditOwned};
use sw_api_types::{EntryRef, RunId, TAPE_NAME_MAX, TapeId, TrackRef};
use ww_api::prelude::MaxLen;

/// A tape an extract made, and the entry that made it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Extracted {
    /// The new tape.
    pub tape: TapeId,
    /// The entry of the project track, which an undo takes back.
    pub entry: EntryRef,
}

impl Tapes {
    /// Moves the runs of `tracks` to a new tape named `name`, else "tape-N", as one entry of `by`. A tape left without
    /// runs goes.
    ///
    /// # Errors
    ///
    /// [ArgumentError::NoItems] for no track. [ItemError::Tape] with [TapeError::Unknown] for a track of no run of the
    /// session, [TapeError::PartOfRun] for a run with a track not named, [TapeError::TooMany] when the session holds
    /// [TAPES_MAX] tapes. [ItemError::Store] when the project refuses.
    ///
    /// # Panics
    ///
    /// When a tape the session just put has no item.
    pub fn extract(
        &mut self,
        by: Editor<'_>,
        tracks: &[TrackRef],
        name: Option<MaxLen<String, TAPE_NAME_MAX>>,
    ) -> Result<Extracted, ItemError> {
        let runs = self.whole_runs(tracks)?;
        if self.tapes.len() >= TAPES_MAX {
            return Err(ItemError::Tape(TapeError::TooMany { max: TAPES_MAX }));
        }
        // Every tape has its item, which the entry changes.
        self.put_tapes().map_err(ItemError::Tape)?;
        let id = self.new_tape_id();
        let name = name.unwrap_or_else(|| default_name(id));
        let moved: Vec<&Run> = self.tapes.iter().flat_map(|tape| &tape.runs).filter(|run| runs.contains(&run.id())).collect();
        let new = stored::payload_of(Parts { id, name: &name, gathers: false }, &moved).map_err(ItemError::Tape)?;
        let mut left = Vec::new();
        for tape in self.tapes.iter().filter(|tape| tape.runs.iter().any(|run| runs.contains(&run.id()))) {
            let item = tape.item().expect("every tape was put");
            let stay = off::listed(&tape.runs, off::of(&self.off, tape.id()), |run| !runs.contains(&run.id()));
            left.push(if stay.is_empty() {
                ItemEditOwned::Delete(DeleteItem { id: item })
            } else {
                let parts = Parts { id: tape.id(), name: tape.name(), gathers: tape.gathers() };
                ItemEditOwned::Put(user_item(item, stored::payload_of(parts, &stay).map_err(ItemError::Tape)?))
            });
        }
        let entry = self.edit(by, |_, at| {
            let item = at.item_id(0).ok_or(ItemError::ItemIds)?;
            let mut edits = vec![ItemEditOwned::Put(user_item(item, new))];
            edits.extend(left);
            Ok(CallOwned::EditItems(EditItemsOwned { edits }))
        })?;
        self.resync();
        Ok(Extracted { tape: id, entry })
    }

    /// The runs `tracks` make up, each whole.
    fn whole_runs(&self, tracks: &[TrackRef]) -> Result<BTreeSet<RunId>, ItemError> {
        if tracks.is_empty() {
            return Err(ItemError::Argument(ArgumentError::NoItems));
        }
        let state = self.captures().store().project().state();
        let mut named: BTreeMap<RunId, BTreeSet<_>> = BTreeMap::new();
        for track in tracks {
            named.entry(track.run).or_default().insert(track.track);
        }
        for (run, tracks) in &named {
            let held = state.runs.get(run).filter(|_| self.run(*run).is_some());
            let held = held.ok_or(ItemError::Tape(TapeError::Unknown))?;
            if !tracks.is_subset(&held.tracks) {
                return Err(ItemError::Tape(TapeError::Unknown));
            }
            // the store's own tracks go with their run
            let own = self.captures().store().own_tracks(*run).map_err(ItemError::Store)?;
            if held.tracks.difference(&own).ne(tracks.difference(&own)) {
                return Err(ItemError::Tape(TapeError::PartOfRun));
            }
        }
        Ok(named.into_keys().collect())
    }

    /// Puts each run on the tape whose item lists it, after an entry that may have changed the items. A run no item
    /// lists stays on its tape, except one of made tracks or a clip, which an undo took back (SCR-1). A tape left without
    /// runs goes from the session.
    pub(crate) fn resync(&mut self) {
        let before = self.layout();
        let state = self.captures().store().project().state();
        let items = stored::tape_items(&state);
        let (mut shells, mut pool, mut origin) = self.emptied();
        self.settle_off(&state, &mut shells, (&mut pool, &mut origin));
        let mut tapes = Vec::new();
        for (item, found) in &items {
            let mut tape = match shells.iter().position(|shell| shell.item() == Some(*item)) {
                Some(at) => shells.swap_remove(at),
                None => self.tape_for(*item, found, &shells, &tapes),
            };
            self.fill(&mut tape, found, &mut pool);
            tapes.push(tape);
        }
        self.take_off_clips(&mut pool);
        // The shells of items gone keep the runs no item lists, unstored.
        for shell in &mut shells {
            shell.item = None;
            shell.stored = false;
        }
        tapes.append(&mut shells);
        self.leave(&mut tapes, pool, &origin);
        for tape in tapes.iter().filter(|tape| tape.runs.is_empty()) {
            self.keep_shell(tape);
        }
        tapes.retain(|tape| !tape.runs.is_empty());
        for tape in &mut tapes {
            tape.runs.sort_by_key(Run::start);
        }
        tapes.sort_by_key(Tape::start);
        self.tapes = tapes;
        if self.layout() != before {
            self.moved.tapes = true;
        }
    }

    /// Puts on `tape` the runs its item `found` lists: out of `pool`, or made tracks and clips an undo took back before.
    fn fill(&mut self, tape: &mut Tape, found: &sw_items::tape::TapeOwned, pool: &mut BTreeMap<RunId, Run>) {
        for listed in stored::runs_of(found) {
            if let Some(run) = pool.remove(&listed.run) {
                tape.runs.push(run);
            } else if let Some(run) = self.take_aside(listed.run) {
                tape.stored = false;
                tape.runs.push(run);
            } else if let Some(run) = self.bring_back_clip(listed.run) {
                tape.runs.push(run);
            }
        }
    }

    /// Leaves each run of `pool`, which no item lists, on its tape of `tapes`, the one it came from by `origin`. One of
    /// made tracks goes aside.
    ///
    /// # Panics
    ///
    /// When the tape a run came from is not in `tapes`.
    fn leave(&mut self, tapes: &mut [Tape], pool: BTreeMap<RunId, Run>, origin: &BTreeMap<RunId, TapeId>) {
        for (id, run) in pool {
            let tape = tapes.iter_mut().find(|tape| Some(tape.id()) == origin.get(&id).copied());
            let tape = tape.expect("a run's tape is kept as a shell");
            tape.stored = false;
            if run.made().is_some() {
                self.set_aside(run);
            } else {
                tape.push(run);
            }
        }
    }

    /// Takes every tape out of the session, each emptied of its runs: the shells, the runs by id, and the tape each run
    /// came from.
    fn emptied(&mut self) -> (Vec<Tape>, BTreeMap<RunId, Run>, BTreeMap<RunId, TapeId>) {
        let mut origin = BTreeMap::new();
        let mut pool = BTreeMap::new();
        let mut shells = Vec::new();
        for mut tape in core::mem::take(&mut self.tapes) {
            for run in core::mem::take(&mut tape.runs) {
                origin.insert(run.id(), tape.id());
                pool.insert(run.id(), run);
            }
            shells.push(tape);
        }
        (shells, pool, origin)
    }

    /// Each tape's id with the ids of its runs.
    fn layout(&self) -> Vec<(TapeId, Vec<RunId>)> {
        self.tapes.iter().map(|tape| (tape.id(), tape.runs.iter().map(Run::id).collect())).collect()
    }

    /// A tape for the item `item` that holds `found`, its id unless a tape of `shells` or `tapes` has that id.
    fn tape_for(&mut self, item: EntryRef, found: &sw_items::tape::TapeOwned, shells: &[Tape], tapes: &[Tape]) -> Tape {
        let taken = |id: TapeId| shells.iter().chain(tapes).any(|tape| tape.id() == id);
        let id = match found.id.map(TapeId).filter(|id| !taken(*id)) {
            Some(id) => {
                self.next_tape = self.next_tape.max(id.0.saturating_add(1));
                id
            }
            None => self.new_tape_id(),
        };
        let mut tape = Tape::new(id, found.name.clone(), found.gathers);
        tape.item = Some(item);
        tape.stored = true;
        tape
    }
}
