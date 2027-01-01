//! The takes of a session's sound cards that run or wait for their device, what is known of them, and their stop.
//!
//! [crate::sound_take] begins them. A take of a source outside the devices is among them too: [crate::outside] begins that.

use crate::host::RecordedSession;
use crate::marks;
use crate::state::takes::Held;
use crate::state::takes::Outside;
use sw_api_types::SourceRefOwned;
use sw_session_host::lock::locked;
use sw_sound_take::SoundTake;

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
