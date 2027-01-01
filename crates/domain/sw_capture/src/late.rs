//! A run read with the items that came late to it: those the store wrote into a backfill run beside it, each in its place in
//! time.
//!
//! A place in the joined order moves as late items come. What names an item for good is the run that holds it and its
//! ordinal there, so an item is looked up by that name ([RunWithLate::times_of]).

use eventfull_core::{ItemRef, RunId, StoreNote, TrackId};
use eventfull_store::{ItemTimes, JoinedReads, JoinedRun, LateRead, Refused, RunSnapshot, Store, StoreError};
use std::sync::Arc;

/// The run whose tracks hold the items of `run` in `store`: another one for a run of late items, else `run` itself. A run
/// whose definitions do not read is its own.
pub fn home_of(store: &Store, run: RunId) -> RunId {
    let described = store.described(run).ok();
    let of = described.and_then(|described| {
        described.notes.iter().find_map(|note| match note {
            StoreNote::Backfill { of } => Some(*of),
            _ => None,
        })
    });
    of.unwrap_or(run)
}

/// Where the run's own items are read from.
#[derive(Debug)]
enum Own {
    /// Its writer's memory: its newest items are in no file yet.
    Written(Box<RunSnapshot>),
    /// The project.
    Kept(Box<JoinedRun>),
}

/// A run, written still or closed, whose tracks are read with their late items in place.
#[derive(Debug)]
pub struct RunWithLate<'s> {
    store: &'s Store,
    own: Own,
}

impl<'s> RunWithLate<'s> {
    /// Run `run` of `store` as it is now: from its writer's memory while it is written, else from the project.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store does not read, or has no such run.
    pub fn open(store: &'s Store, run: RunId) -> Result<Self, StoreError> {
        match store.snapshot()?.runs.remove(&run) {
            Some(written) => Ok(Self::written(store, written)),
            None => Self::kept(store, run),
        }
    }

    /// The run `written`, as its writer held it when the snapshot was taken.
    pub fn written(store: &'s Store, written: RunSnapshot) -> Self {
        Self { store, own: Own::Written(Box::new(written)) }
    }

    /// Run `run` as the files of `store` hold it.
    ///
    /// # Errors
    ///
    /// As [Self::open].
    pub fn kept(store: &'s Store, run: RunId) -> Result<Self, StoreError> {
        Ok(Self { store, own: Own::Kept(Box::new(store.read_joined(run)?)) })
    }

    /// The items of events track `track` by their places in time; `None` for a run without the track.
    ///
    /// # Errors
    ///
    /// [StoreError] when the track is no events track or does not read.
    pub fn events(&self, track: TrackId) -> Result<Option<JoinedReads<'_>>, StoreError> {
        match &self.own {
            Own::Written(run) => {
                let Some(own) = run.tracks.get(&track) else { return Ok(None) };
                let own = own.reads(Arc::clone(self.store.cache()))?;
                let late = self.store.late(run.run, track, LateRead::Whole)?;
                Ok(Some(JoinedReads::new(run.run, own, late)))
            }
            Own::Kept(run) => match run.events(track) {
                Err(StoreError::Refused(Refused::UnknownTrackId { .. })) => Ok(None),
                reads => reads.map(Some),
            },
        }
    }

    /// The place in `reads`, those of `track`, past the last item that keeps its place among the run's own. A late item may
    /// still come before it.
    ///
    /// # Errors
    ///
    /// [StoreError] when the track does not read.
    pub fn settled_end(&self, track: TrackId, reads: &JoinedReads<'_>) -> Result<u64, StoreError> {
        match &self.own {
            Own::Written(run) => reads.own_place(run.tracks.get(&track).map_or(0, |track| track.stable_items())),
            Own::Kept(_) => Ok(reads.end()),
        }
    }

    /// When `item`, one of this run or one that came late to it, starts and ends, on the clock of its track; `None` when the
    /// run has no such track, or the track no such item.
    ///
    /// # Errors
    ///
    /// [StoreError] when the track does not read.
    pub fn times_of(&self, item: ItemRef) -> Result<Option<ItemTimes>, StoreError> {
        let Some(reads) = self.events(item.track)? else { return Ok(None) };
        let place = reads.place_of(item.run, item.ordinal)?;
        Ok(place.map(|place| reads.times(place)).transpose()?.flatten())
    }
}
