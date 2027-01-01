//! The takes of a session that run or wait for their device, and what is known of them.

use super::names::Names;
use eventfull_audio_in::TakeOwned;
use futures_channel::oneshot;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use sw_api_types::{RunId, SourceRefOwned};
use sw_capture::eventfull_store::Store;
use sw_session_host::lock::locked;
use sw_sound::TakeName;
use sw_sound_take::{Gaps, SoundTake, Tally};
use ww_si::Count;
use ww_si::units::Item;

/// A take of a source outside the devices that runs.
///
/// Dropping it ends it, with nobody waiting for its end.
pub trait OutsideTake: Send {
    /// Asks it to end, and does not wait.
    fn ask_stop(&self);

    /// Asks it to end and waits until its run is on its tape, but no more than a moment: it goes on by itself then.
    fn stop(self: Box<Self>);
}

/// The takes of a session.
#[derive(Default)]
pub struct Takes {
    /// Those of its recording, until it stops.
    pub(crate) held: Mutex<Vec<Held>>,
    /// Those of its sources outside the devices, until each stops: at most one of each source.
    pub(crate) outside: Mutex<Vec<Outside>>,
    /// The gaps of the last take of each card that began here, by the card's role.
    pub(crate) gaps: Mutex<BTreeMap<String, Tally>>,
    names: Names,
}

impl Takes {
    /// The take that `run` of `store` is; `None` for a file's.
    pub(crate) fn name(&self, store: &Store, run: RunId) -> Option<TakeName> {
        self.names.of(store, run)
    }

    /// The gaps of take `number` of the card under `role`; `None` for one that did not begin here.
    pub(crate) fn gaps(&self, role: &str, number: Count<Item, u32>) -> Option<Gaps> {
        let tallies = locked(&self.gaps);
        tallies.get(role).filter(|tally| tally.number == number).map(|tally| tally.gaps)
    }

    /// Whether take `number` of the card under `role` began on other tracks than the take before, which it goes on with.
    pub(crate) fn is_apart(&self, role: &str, number: Count<Item, u32>) -> bool {
        locked(&self.gaps).get(role).is_some_and(|tally| tally.number == number && tally.apart)
    }

    /// Adds up what `take` of the card under `role` tells of its gaps.
    pub(crate) fn hear(&self, role: &str, take: &TakeOwned) {
        if let Some(tally) = locked(&self.gaps).get_mut(role).filter(|tally| tally.number == take.number) {
            tally.hear(take);
        }
    }
}

/// A source that records in takes: the one that runs, or the last one while its device is away.
pub(crate) struct Held {
    pub(crate) role: String,
    /// Tells it from a later recording of the same source.
    pub(crate) id: Arc<()>,
    pub(crate) take: SoundTake,
    /// Ends the work that keeps it going, as it drops.
    pub(crate) _until: oneshot::Sender<()>,
}

/// A take of a source outside the devices.
pub(crate) struct Outside {
    pub(crate) source: SourceRefOwned,
    /// Tells it from a later recording of the same source.
    pub(crate) id: Arc<()>,
    /// It; `None` while it begins.
    pub(crate) take: Option<Box<dyn OutsideTake>>,
}

impl Held {
    /// Its role and its take, no longer kept going.
    pub(crate) fn into_take(self) -> (String, SoundTake) {
        (self.role, self.take)
    }
}
