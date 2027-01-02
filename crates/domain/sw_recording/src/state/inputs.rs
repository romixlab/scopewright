//! What the process keeps of its inputs beside their devices: what is read or recorded, what waits, and what is not there.

use crate::state::waits::Away;
use crate::state::waits::Wait;
use crate::state::waits::Waiting;
use crate::state::waits::Waits;
use crate::streaming::Connection;
use futures_channel::oneshot;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Mutex;
use sw_api_types::SourceRefOwned;
use sw_devices::StreamReadings;
use sw_session_api::SOURCES_MAX;
use sw_session_api::WhenBack;
use sw_session_host::lock::locked;

/// The roles whose card is being opened, each with the callers that wait for it: a second open of a card would put a new
/// connection in the place of the one the first caller reads.
#[derive(Default)]
pub(crate) struct Opening(Mutex<BTreeMap<String, Vec<oneshot::Sender<()>>>>);

/// The one caller that may open the card under `role`, until this drops.
pub(crate) struct Turn<'a> {
    opening: &'a Opening,
    role: &'a str,
}

impl Opening {
    /// Waits until no other caller opens the card under `role`.
    pub(crate) async fn turn<'a>(&'a self, role: &'a str) -> Turn<'a> {
        loop {
            let ended = {
                let mut roles = locked(&self.0);
                let Some(waiting) = roles.get_mut(role) else {
                    roles.insert(role.to_owned(), Vec::new());
                    return Turn { opening: self, role };
                };
                let (ends, ended) = oneshot::channel();
                waiting.push(ends);
                ended
            };
            // nothing is sent: the sender drops as the turn ends
            ended.await.ok();
        }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        // outside the lock: the callers woken look at it
        let waiting = locked(&self.opening.0).remove(self.role);
        drop(waiting);
    }
}

/// The inputs that are not on their devices, each with the connection that answered so. Past [SOURCES_MAX], what a
/// session lists, the oldest is forgotten and asked again.
#[derive(Default)]
pub(crate) struct Lacking(Mutex<Vec<(SourceRefOwned, Connection)>>);

impl Lacking {
    /// Notes whether the device of `source` `has` it, as it answered on `connection`; whether that is news.
    pub(crate) fn note(&self, source: &SourceRefOwned, connection: &Connection, has: bool) -> bool {
        let mut lacking = locked(&self.0);
        lacking.retain(|(_, connection)| connection.is_open());
        let known = lacking.iter().position(|(lacked, _)| lacked == source);
        let was = known.map(|at| lacking.remove(at));
        if has {
            return was.is_some();
        }
        if lacking.len() >= SOURCES_MAX {
            lacking.remove(0);
        }
        lacking.push((source.clone(), connection.clone()));
        was.is_none_or(|(_, before)| !before.is(connection))
    }

    /// Whether the device answered on `connection` that it does not have `source`.
    pub(crate) fn holds(&self, source: &SourceRefOwned, connection: &Connection) -> bool {
        let lacking = locked(&self.0);
        lacking.iter().any(|(lacked, on)| lacked == source && on.is(connection))
    }
}

/// What the process keeps of its inputs beside their devices.
#[derive(Default)]
pub struct Inputs {
    /// The streams read or recorded, one per source.
    pub(crate) streams: Mutex<Vec<SharedStream>>,
    /// The key of the device last seen under each role, at most one per slot.
    pub(crate) keys: Mutex<BTreeMap<String, String>>,
    /// What happens when a device comes back, by its key; one that is not here resumes.
    back: Mutex<BTreeMap<String, WhenBack>>,
    /// The recordings that wait for their device.
    waits: Arc<Mutex<Waits>>,
    /// The closed sound cards being opened.
    pub(crate) opening: Opening,
    /// The inputs that are not on their devices.
    pub(crate) lacking: Lacking,
    /// The registers read on a timer (I2C-6).
    pub(crate) registers: crate::state::timers::Registers,
    /// The CAN frames sent on a timer (CAN-7).
    pub(crate) can_timers: crate::state::can_timers::CanTimers,
    /// How far the recorded sources are behind (REC-26).
    pub(crate) delays: crate::state::delays::DelayTracks,
}

/// The readings of a stream over one connection of its device.
pub(crate) struct SharedStream {
    pub(crate) source: SourceRefOwned,
    pub(crate) connection: Connection,
    pub(crate) readings: Arc<StreamReadings>,
}

impl Inputs {
    /// What happens when the device of `key` is unplugged while it records and comes back (REC-19).
    #[must_use]
    pub fn when_back(&self, key: &str) -> WhenBack {
        locked(&self.back).get(key).copied().unwrap_or(WhenBack::Resume)
    }

    /// Sets [Self::when_back]; whether there was room for it, at most [WHEN_BACK_MAX] devices.
    #[must_use]
    pub(crate) fn set_when_back(&self, key: &str, then: WhenBack) -> bool {
        let mut back = locked(&self.back);
        if then == WhenBack::Resume {
            // what a device does without an entry
            back.remove(key);
            return true;
        }
        if back.len() >= WHEN_BACK_MAX && !back.contains_key(key) {
            return false;
        }
        back.insert(key.to_owned(), then);
        true
    }

    /// Tells `away` as waiting for its device until the [Wait] is dropped or ended. There is one per source that
    /// records, so [RECORD_SOURCES_MAX](sw_capture_api::RECORD_SOURCES_MAX) of each session bounds them.
    pub(crate) fn wait(&self, away: Away) -> Wait {
        let (stop, stopped) = oneshot::channel();
        let mut waits = locked(&self.waits);
        let id = waits.next;
        waits.next += 1;
        waits.waiting.push(Waiting { id, away, stop, ask: None });
        Wait { waits: Arc::clone(&self.waits), id, stopped }
    }

    /// The sources whose recording waits for their device.
    pub(crate) fn waiting(&self) -> Vec<SourceRefOwned> {
        locked(&self.waits).waiting.iter().map(|wait| wait.away.info.source.clone()).collect()
    }

    /// The same sources, as they are told while their device is away.
    pub fn away(&self) -> Vec<Away> {
        locked(&self.waits).waiting.iter().map(|wait| wait.away.clone()).collect()
    }

    /// Has the recording of `source` tried again, which did not go on though its device is there; whether there is one.
    pub(crate) fn record_on(&self, source: &SourceRefOwned) -> bool {
        let ask = {
            let mut waits = locked(&self.waits);
            let Some(wait) = waits.waiting.iter_mut().find(|wait| wait.away.info.source == *source) else {
                return false;
            };
            let Some(stuck) = &mut wait.away.stuck else { return false };
            if stuck.is_trying {
                return true;
            }
            stuck.is_trying = true;
            wait.ask.clone()
        };
        // outside the lock: what it wakes looks at the waits
        if let Some(mut ask) = ask {
            // full: it is asked already
            ask.try_send(()).ok();
        }
        true
    }

    /// Ends the waits of the sources `ended` names.
    pub(crate) fn stop_waiting(&self, ended: impl Fn(&SourceRefOwned) -> bool) {
        let stopped: Vec<_> = locked(&self.waits).waiting.extract_if(.., |wait| ended(&wait.away.info.source)).collect();
        for wait in stopped {
            // a recording that went on meanwhile listens no more
            wait.stop.send(()).ok();
        }
    }
}

/// Most devices whose [WhenBack] is kept.
pub(crate) const WHEN_BACK_MAX: usize = 256;
