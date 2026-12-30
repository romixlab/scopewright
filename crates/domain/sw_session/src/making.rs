//! Tracks a caller makes and fills on the tapes (SCR-1), each run shown by an entry of its maker.

use crate::added::AddedBy;
use crate::items::{Editor, ItemError};
#[cfg(doc)]
use crate::made::Unfit;
use crate::made::{MadeError, MadePayload, MadeRun, MadeSamples, MadeTrack, MadeTracks, NewMade};
use crate::off;
use crate::run::{Run, RunKind};
use crate::stored;
use crate::tape_error::TapeError;
use crate::tapes::{Joins, Tapes, not_shown};
use logweaver_marks::Text;
use std::collections::BTreeSet;
use sw_api_types::eventfull_core::{CallOwned, ShowPutsOwned};
use sw_api_types::{ActorId, EntryRef, RunId, SessionTime, TapeRun, TrackId, TrackRef};
use sw_capture::eventfull_store::{Aborted, PreparedPut};
use ww_si::Count;
use ww_si::units::{Byte, Item};

#[cfg(test)]
mod tests;

impl Tapes {
    /// Makes `tracks` on a new run of the tape `joins` names, as one entry of `by`: only that actor fills them. At most
    /// `open_max` such runs are open at once.
    ///
    /// # Errors
    ///
    /// [ItemError::Tape] with [TapeError::TooManyOpen] when `open_max` runs are open, [TapeError::Unknown],
    /// [TapeError::Full] or [TapeError::TooMany] when the tape has no room, [TapeError::Capture] when the store refuses
    /// a track. [ItemError::Store] when the project refuses the entry. The run is dropped then.
    ///
    /// # Panics
    ///
    /// Never: the run was placed on a tape just before.
    pub fn make_tracks(&mut self, by: Editor<'_>, joins: Joins, tracks: &[NewMade], open_max: usize) -> Result<MadeRun, ItemError> {
        if self.made_open().count() >= open_max {
            return Err(ItemError::Tape(TapeError::TooManyOpen { max: open_max }));
        }
        let at = self.room_for(&joins).map_err(ItemError::Tape)?;
        let mut capture = self.begin_run(None).map_err(ItemError::Tape)?;
        let made = MadeTracks::add(&mut capture, by.actor, tracks);
        let mut run = Run::written((capture, self.captures().clock().key()), RunKind::Bench, by.now);
        let ids: Vec<TrackId> = match made {
            Ok(made) => {
                let ids = made.tracks.iter().map(MadeTrack::id).collect();
                run.made = Some(made);
                ids
            }
            Err(error) => {
                if let Err(left) = run.drop_from(self.captures(), "a track was refused") {
                    not_shown(&left);
                }
                return Err(ItemError::Tape(TapeError::Capture(error)));
            }
        };
        run.is_new = true;
        let at = self.add_run(at, joins, run);
        let shown = self.list_made(at).map_err(ItemError::Tape).and_then(|()| self.show_new(by, at.run, &ids));
        match shown {
            Ok(entry) => Ok(MadeRun { at, tracks: ids, entry }),
            Err(error) => {
                if let Err(left) = self.drop_run(at.run) {
                    not_ended(&left);
                }
                Err(error)
            }
        }
    }

    /// Has the project list the run of `at` at once, so that a crash leaves it on its tape: the app puts the item of the
    /// tape. Where an actor's entry changed that item last, the next save puts it instead: that actor could not undo the
    /// entry any more.
    fn list_made(&mut self, at: TapeRun) -> Result<(), TapeError> {
        let app = self.captures.actor().id;
        let project = self.captures.store().project();
        let tape = self.tapes.iter_mut().find(|tape| tape.id() == at.tape).expect("the run was placed on it");
        let changed = tape.item().and_then(|item| project.item_version(item));
        if changed.and_then(|entry| project.actor_of(entry)).is_some_and(|actor| actor != app) {
            return Ok(());
        }
        let runs = off::listed(&tape.runs, off::of(&self.off, tape.id()), |_| true);
        tape.item = Some(stored::put(&self.captures, tape, &runs)?);
        tape.stored = true;
        Ok(())
    }

    /// Shows `tracks`, all that `run` holds, as an entry of `by`. It touches no item, so a save leaves its undo as it is.
    /// The tracks show over all of the timeline: their items lie where the caller says, and no other run but a clip holds
    /// them, so they hide nothing.
    fn show_new(&mut self, by: Editor<'_>, run: RunId, tracks: &[TrackId]) -> Result<EntryRef, ItemError> {
        let put = PreparedPut { run, tracks: tracks.to_vec(), range: None, over: Vec::new() };
        let captures = self.captures();
        let put = captures.store().prepare_put(captures.actor(), put, Aborted::Refuse);
        let show = vec![put.map_err(|error| ItemError::Tape(off::refused(error)))?];
        self.edit(by, |_, _| {
            Ok(CallOwned::ShowPuts(ShowPutsOwned { show, hide: Vec::new(), items: Vec::new(), paths: Vec::new() }))
        })
    }

    /// The runs of made tracks still open.
    fn made_open(&self) -> impl Iterator<Item = (RunId, &MadeTracks)> {
        let runs = self.tapes.iter().flat_map(|tape| &tape.runs).filter(|run| run.is_filled());
        runs.filter_map(|run| Some((run.id(), run.made()?)))
    }

    /// Who fills tracks they made now, each once, in the order of the tapes.
    pub fn fillers(&self) -> Vec<ActorId> {
        let mut fillers = Vec::new();
        for (_, made) in self.made_open() {
            if !fillers.contains(&made.owner) {
                fillers.push(made.owner);
            }
        }
        fillers
    }

    /// The track `track`, which `actor` made and may fill.
    ///
    /// # Errors
    ///
    /// [MadeError::NotMade] for a track no caller made or whose run ended, [MadeError::NotOwner] for one of another
    /// actor.
    pub fn made_track(&self, track: TrackRef, actor: ActorId) -> Result<&MadeTrack, MadeError> {
        let run = self.run(track.run).map(|(_, run)| run).filter(|run| run.is_filled());
        let made = run.and_then(Run::made).ok_or(MadeError::NotMade)?;
        if made.owner != actor {
            return Err(MadeError::NotOwner);
        }
        made.tracks.iter().find(|made| made.id() == track.track).ok_or(MadeError::NotMade)
    }

    /// Appends `items` to `track` as `actor`, counted for `by` within `max` ([Self::count_added]): none when one does not fit the track, or all of them what the session
    /// takes. How many it holds then.
    ///
    /// # Errors
    ///
    /// As [Self::made_track]. [Unfit::OutOfOrder] for an item before the last one, [Unfit::NoSpans] for one with
    /// an end on another track than of spans, [Unfit::Backward] for one that ends before it starts.
    /// [MadeError::Full] when they go past what scripts and agents may add ([Self::count_added]).
    /// [MadeError::Store] when the store refuses one, which tells how many before it are written.
    pub fn append_made(
        &mut self,
        (track, actor): (TrackRef, ActorId),
        (by, max): (AddedBy, Count<Byte, u64>),
        items: &[MadePayload],
    ) -> Result<Count<Item, u64>, MadeError> {
        self.made_track(track, actor)?.check(items)?;
        self.count_added((by, max), MadePayload::size(items)).map_err(MadeError::Full)?;
        let done = self.write_made(track, items);
        if let Err(MadeError::Store { kept, .. }) = &done {
            self.uncount_added(by, MadePayload::size(&items[*kept..]));
        }
        done
    }

    /// Appends `samples` to the series `track` as `actor`, counted for `by` within `max` ([Self::count_added]): all of
    /// them or none. How many samples it holds then.
    ///
    /// # Errors
    ///
    /// As [Self::made_track]. [WrongTrack::NotSeries](crate::WrongTrack::NotSeries) for a track of items,
    /// [Unfit::PartOfSample] for numbers that leave a sample unfinished, [Unfit::OutOfOrder] for a time before the last sample ended,
    /// [Unfit::PastClock] past the end of the clock. [MadeError::Full] as [Self::append_made], and
    /// [MadeError::Store] when the store refuses them.
    pub fn append_samples(
        &mut self,
        (track, actor): (TrackRef, ActorId),
        (by, max): (AddedBy, Count<Byte, u64>),
        samples: &MadeSamples<'_>,
    ) -> Result<Count<Item, u64>, MadeError> {
        self.made_track(track, actor)?.check_samples(samples)?;
        self.count_added((by, max), samples.size()).map_err(MadeError::Full)?;
        let done = self.filled_track(track).and_then(|made| made.append_samples(samples));
        if done.is_err() {
            self.uncount_added(by, samples.size());
        }
        done
    }

    /// Writes `items` to `track`, which a caller made and still fills.
    fn write_made(&mut self, track: TrackRef, items: &[MadePayload]) -> Result<Count<Item, u64>, MadeError> {
        self.filled_track(track)?.append(items)
    }

    /// `track`, which a caller made and still fills, to write to.
    fn filled_track(&mut self, track: TrackRef) -> Result<&mut MadeTrack, MadeError> {
        let made = self.run_mut(track.run).made.as_mut().ok_or(MadeError::NotMade)?;
        made.tracks.iter_mut().find(|kept| kept.id() == track.track).ok_or(MadeError::NotMade)
    }

    /// Ends the run `run` of tracks `actor` made, at `now`.
    ///
    /// # Errors
    ///
    /// [MadeError::NotMade] for a run no caller made, that ended or that lies on another tape, [MadeError::NotOwner]
    /// for one of another actor, [MadeError::Tape] when it does not close.
    pub fn finish_made(&mut self, run: TapeRun, actor: ActorId, now: SessionTime) -> Result<(), MadeError> {
        if self.tape_run(run.run) != Some(run) {
            return Err(MadeError::NotMade);
        }
        let owner = self.made_open().find(|(open, _)| *open == run.run).map(|(_, made)| made.owner);
        if owner.ok_or(MadeError::NotMade)? != actor {
            return Err(MadeError::NotOwner);
        }
        self.close_run(run.run, now).map_err(MadeError::Tape)
    }

    /// Ends the runs of made tracks whose actor is not among `connected`, at `now`.
    pub fn finish_made_of_left(&mut self, connected: &[ActorId], now: SessionTime) {
        let left: Vec<RunId> = self.made_open().filter(|(_, made)| !connected.contains(&made.owner)).map(|(run, _)| run).collect();
        for run in left {
            if let Err(error) = self.close_run(run, now) {
                not_ended(&error);
            }
        }
    }

    /// Shows the stored runs of made tracks nothing shows, as an app before 0.37 left them; a project open to read stays
    /// as it is.
    pub(crate) fn show_unshown(&self) {
        let store = self.captures().store();
        let Ok(shown) = store.snapshot() else { return };
        if store.is_read_only() {
            return;
        }
        let shown: BTreeSet<RunId> = shown.layers.values().flatten().map(|layer| layer.run).collect();
        let made = self.tapes.iter().flat_map(|tape| &tape.runs).filter(|run| run.reach.is_some());
        made.filter(|run| !shown.contains(&run.id())).for_each(|run| self.show_made(run.id()));
    }

    /// Shows run `run` of made tracks over all of the timeline: its items lie where the caller says, and no other run
    /// but a clip holds its tracks, so it hides nothing.
    fn show_made(&self, run: RunId) {
        if let Err(error) = self.captures().show(run) {
            not_shown(&error);
        }
    }
}

/// A run of made tracks did not end as it should, because of `error`.
fn not_ended(error: &TapeError) {
    logweaver_marks::warn!(
        name: "tape.made_not_ended",
        "a run of made tracks did not end: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}
