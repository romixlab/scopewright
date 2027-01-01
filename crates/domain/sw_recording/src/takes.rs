//! The takes of a session's sound cards that run or wait for their device, what is known of them, and their stop.
//!
//! [crate::sound_take] begins them. A take of a source outside the devices is among them too: [crate::outside] begins that.

mod names;

use crate::host::RecordedSession;
use crate::marks;
use crate::outside::OutsideTake;
use eventfull_audio_in::TakeOwned;
use futures_channel::oneshot;
use names::Names;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use sw_api_types::{RunId, SourceRefOwned};
use sw_capture::eventfull_store::Store;
use sw_session_host::lock::locked;
use sw_sound::TakeName;
use sw_sound_take::{Gaps, SoundTake, Tally};
use ww_si::Count;
use ww_si::units::Item;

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
    fn into_take(self) -> (String, SoundTake) {
        (self.role, self.take)
    }
}

/// Stops every take of `session` and waits until each wrote what came before the stop and placed its run. The
/// caller holds no lock of the session: a take places its run through the tapes.
pub fn stop<S: RecordedSession>(session: &S) {
    let takes = core::mem::take(&mut *locked(&session.takes().held));
    let outside = core::mem::take(&mut *locked(&session.takes().outside));
    stop_outside(outside);
    stop_all(takes.into_iter().map(Held::into_take));
}

/// Stops the takes of `session` whose source is among `sources` and waits as [stop] does; gives the sources stopped.
pub(crate) fn stop_some<S: RecordedSession>(session: &S, sources: &[SourceRefOwned]) -> Vec<SourceRefOwned> {
    let stopping: Vec<Held> = {
        let mut takes = locked(&session.takes().held);
        let (stopping, kept) = core::mem::take(&mut *takes)
            .into_iter()
            .partition(|held| sources.contains(&sound_source(&held.role)));
        *takes = kept;
        stopping
    };
    let outside: Vec<Outside> = {
        let mut takes = locked(&session.takes().outside);
        let (stopping, kept) = core::mem::take(&mut *takes).into_iter().partition(|held| sources.contains(&held.source));
        *takes = kept;
        stopping
    };
    let stopped = stopping.iter().map(|held| sound_source(&held.role));
    let stopped = stopped.chain(outside.iter().map(|held| held.source.clone())).collect();
    stop_outside(outside);
    stop_all(stopping.into_iter().map(Held::into_take));
    stopped
}

/// The sources the takes of `session` record, those that wait for their device too.
pub(crate) fn recorded<S: RecordedSession>(session: &S) -> Vec<SourceRefOwned> {
    let cards: Vec<_> = locked(&session.takes().held).iter().map(|held| sound_source(&held.role)).collect();
    let outside = locked(&session.takes().outside).iter().map(|held| held.source.clone()).collect();
    [cards, outside].concat()
}

/// The one source of the sound card's input under `role`.
pub(crate) fn sound_source(role: &str) -> SourceRefOwned {
    sw_session_host::recorders::source_ref(role, &crate::streaming::samples())
}

/// Stops `takes`: all are asked first, then each is waited for.
fn stop_outside(takes: Vec<Outside>) {
    let takes: Vec<_> = takes.into_iter().filter_map(|held| held.take).collect();
    takes.iter().for_each(|take| take.ask_stop());
    takes.into_iter().for_each(|take| take.stop());
}

/// Stops `takes`, each with its role: all are asked first, so they end together, then each is waited for.
fn stop_all(takes: impl Iterator<Item = (String, SoundTake)>) {
    let takes: Vec<_> = takes.collect();
    for (_, take) in &takes {
        take.ask_stop();
    }
    for (role, take) in takes {
        if let Err(error) = take.stop() {
            marks::sound_not_placed(&role, &error);
        }
    }
}
