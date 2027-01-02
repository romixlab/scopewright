//! The runs kept off the timeline (FILE-2): those whose import an undo took back, those a wider file replaced, the
//! files a person removed, and the made tracks an undo took back (SCR-8). Their puts are withheld, so the entry that
//! shows them again finds them as they were.
//!
//! Each waits on a tape of [Tapes]' own list beside the tapes shown, with the id, the name and the item of the tape it was
//! on. The item of a tape goes on listing them, so an undo or a redo finds them after the project was opened again too.

use crate::run::Run;
use crate::tape::{RUNS_MAX, Tape};
use crate::tape_error::TapeError;
use crate::tapes::{Joins, Tapes, not_shown};
use std::collections::BTreeMap;
use sw_api_types::eventfull_core::{CallOwned, ProjectRef, ProjectState, Revert};
use sw_api_types::{EntryRef, RunId, TapeId};
use sw_capture::eventfull_store::{CallMadeError, StoreError};
use sw_capture::{CaptureError, is_taken_off};
use sw_session_clock::RunPlace;

/// What a tape's item lists: the runs of `shown` that `stays` takes, then those of `off`, the newest first, as many as an
/// item holds.
pub(crate) fn listed<'a>(shown: &'a [Run], off: Option<&'a Tape>, stays: impl Fn(&Run) -> bool) -> Vec<&'a Run> {
    let off = off.into_iter().flat_map(|tape| tape.runs.iter().rev());
    shown.iter().filter(|run| stays(run)).chain(off).take(RUNS_MAX).collect()
}

/// The runs of the tape `id` among `off`, those kept off the timeline.
pub(crate) fn of(off: &[Tape], id: TapeId) -> Option<&Tape> {
    off.iter().find(|tape| tape.id() == id && !tape.runs.is_empty())
}

impl Tapes {
    /// Whether run `run` is kept off the timeline: an undo or the removal of its file took it off, and an entry may show
    /// it again.
    pub fn is_off(&self, run: RunId) -> bool {
        self.off.iter().any(|tape| tape.run(run).is_some())
    }

    /// Keeps `run` off the timeline, for the tape that `shell` is, which it was on.
    pub(crate) fn put_off(&mut self, shell: Tape, run: Run) {
        match self.off.iter_mut().find(|tape| tape.id() == shell.id()) {
            // in the order they went, not by start: the newest are listed first
            Some(tape) => tape.runs.push(run),
            None => self.off.push(Tape { runs: vec![run], ..shell }),
        }
    }

    /// Takes the runs that `state` keeps off the timeline out of `pool`, and puts those there that it shows again, for the
    /// tape each was on, which `origin` names and `shells` holds.
    pub(crate) fn settle_off(
        &mut self,
        state: &ProjectState,
        shells: &mut Vec<Tape>,
        (pool, origin): (&mut BTreeMap<RunId, Run>, &mut BTreeMap<RunId, TapeId>),
    ) {
        let placement = self.captures().placement();
        let wall_zero = self.captures().session().wall_zero();
        for off in &mut self.off {
            let held = core::mem::take(&mut off.runs).into_iter();
            let held = held.filter(|run| state.runs.get(&run.id()).is_some_and(|held| !held.hidden));
            let (back, stay): (Vec<Run>, Vec<Run>) = held.partition(|run| !is_taken_off(state, run.id()));
            off.runs = stay;
            if back.is_empty() {
                continue;
            }
            match shells.iter_mut().find(|shell| shell.id() == off.id()) {
                Some(shell) => shell.stored = false,
                None => shells.push(Tape { stored: false, ..off.shell() }),
            }
            for mut run in back {
                let RunPlace { clock, at } = run.place();
                if let Some(now) = placement.place(clock).filter(|now| *now != at) {
                    // moved meanwhile, as the clock of a run is that of its copy too
                    run.move_to(RunPlace { clock, at: now }, wall_zero);
                }
                origin.insert(run.id(), off.id());
                pool.insert(run.id(), run);
            }
        }
        let gone: Vec<RunId> = pool.keys().filter(|run| is_taken_off(state, **run)).copied().collect();
        for id in gone {
            let shell = shells.iter_mut().find(|shell| Some(shell.id()) == origin.get(&id).copied());
            if let Some((shell, mut run)) = shell.zip(pool.remove(&id)) {
                // the item lists where the run ends
                shell.stored &= !end_filled(&mut run);
                self.put_off(shell.shell(), run);
            }
        }
        self.off.retain(|tape| !tape.runs.is_empty());
    }

    /// Notes for the runs kept off `tape`, which leaves the session without runs, how it was named and stored; whether
    /// there are any, so that its item stays.
    pub(crate) fn keep_shell(&mut self, tape: &Tape) -> bool {
        let Some(off) = self.off.iter_mut().find(|off| off.id() == tape.id() && !off.runs.is_empty()) else {
            return false;
        };
        *off = Tape { runs: core::mem::take(&mut off.runs), ..tape.shell() };
        true
    }

    /// The tape that gathers the session's runs, where all of its runs are kept off: a new run joins it.
    pub(crate) fn gathering_off(&self, joins: &Joins) -> Option<Tape> {
        let gathers = self.off.iter().find(|tape| tape.gathers()).filter(|_| *joins == Joins::Gathering)?;
        Some(Tape { stored: false, ..gathers.shell() })
    }

    /// Puts each tape changed as its item of the project, those included whose runs are all kept off the timeline.
    pub(crate) fn put_tapes(&mut self) -> Result<(), TapeError> {
        for tape in &mut self.tapes {
            if !tape.stored {
                let runs = listed(&tape.runs, of(&self.off, tape.id()), |_| true);
                tape.item = Some(crate::stored::put(&self.captures, tape, &runs)?);
                tape.stored = true;
            }
        }
        let shown = &self.tapes;
        for tape in self.off.iter_mut().filter(|off| !off.stored && !shown.iter().any(|tape| tape.id() == off.id())) {
            let runs = listed(&[], Some(tape), |_| true);
            tape.item = Some(crate::stored::put(&self.captures, tape, &runs)?);
            tape.stored = true;
        }
        Ok(())
    }

    /// Whether a tape whose runs are all kept off changed since its item was put.
    pub(crate) fn off_unstored(&self) -> bool {
        let mut alone = self.off.iter().filter(|off| self.tape(off.id()).is_none());
        alone.any(|off| !off.stored)
    }

    /// The runs kept off `tape`, no longer the session's.
    pub(crate) fn take_off(&mut self, tape: TapeId) -> Vec<Run> {
        let at = self.off.iter().position(|off| off.id() == tape);
        at.map_or_else(Vec::new, |at| self.off.remove(at).runs)
    }

    /// Hides run `run`, which is kept off the timeline, in the store for good. The item of a tape that held nothing else
    /// goes.
    pub(crate) fn drop_off(&mut self, run: RunId) -> Result<(), TapeError> {
        let mut emptied = None;
        for tape in &mut self.off {
            if let Some(at) = tape.runs.iter().position(|held| held.id() == run) {
                tape.stored = false;
                let dropped = tape.runs.remove(at);
                dropped.drop_from(&self.captures, "the run was dropped").map_err(TapeError::Capture)?;
                if tape.runs.is_empty() && !self.tapes.iter().any(|shown| shown.id() == tape.id()) {
                    emptied = tape.item();
                }
            }
        }
        self.off.retain(|tape| !tape.runs.is_empty());
        match emptied {
            Some(item) => crate::item::delete(&self.captures, item).map_err(TapeError::Capture),
            None => Ok(()),
        }
    }

    /// Takes back, as the app, every entry in force that shows or hides nothing but runs of `runs`, the newest first. The
    /// runs are about to go for good: left in force, such an entry would be the next undo of a person, with nothing to see.
    pub(crate) fn take_back_shows(&self, runs: &[RunId]) {
        let app = self.captures().actor();
        for of in self.shows_of(runs) {
            let made = self.captures().store().call_made_as(app, |model, _| {
                // one that an entry before in this list took back is not in force any more
                model.in_force(of).then_some(CallOwned::Revert(Revert { of })).ok_or(())
            });
            if let Err(CallMadeError::Store(error)) = made {
                crate::file::left(&CaptureError::Store(error));
            }
        }
    }

    /// The entries in force that show or hide runs of `runs` and no other, the newest first.
    fn shows_of(&self, runs: &[RunId]) -> Vec<EntryRef> {
        let app = self.captures().actor();
        // the project is read where a call is made: this one makes none
        let read = self.captures().store().call_made_as(app, |model, next| {
            let EntryRef::Project(next) = next else { return Err(Vec::new()) };
            let entries = (0..next.ordinal).rev().map(|ordinal| EntryRef::Project(ProjectRef { ordinal, ..next }));
            let shows = |at: &EntryRef| match model.call_of(*at) {
                Some(CallOwned::ShowPuts(shows)) => {
                    let mut puts = shows.show.iter().chain(&shows.hide);
                    !(shows.show.is_empty() && shows.hide.is_empty()) && puts.all(|put| runs.contains(&put.run))
                }
                _ => false,
            };
            Err::<CallOwned, Vec<EntryRef>>(entries.filter(shows).filter(|at| model.in_force(*at)).collect())
        });
        match read {
            Err(CallMadeError::Maker(found)) => found,
            Err(CallMadeError::Store(error)) => {
                crate::file::left(&CaptureError::Store(error));
                Vec::new()
            }
            Ok(_) => Vec::new(),
        }
    }
}

/// Ends `run` at its last item where a caller still fills it: nothing more goes on tracks that were taken back. Whether it
/// did.
fn end_filled(run: &mut Run) -> bool {
    if !run.is_filled() {
        return false;
    }
    let end = run.reaches().unwrap_or(run.start());
    if let Err(error) = run.close(end) {
        not_shown(&error);
    }
    true
}

/// The store's refusal as a tape's.
pub(crate) fn refused(error: StoreError) -> TapeError {
    TapeError::Capture(CaptureError::Store(error))
}
