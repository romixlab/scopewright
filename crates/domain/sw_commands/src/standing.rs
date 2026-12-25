//! Which project a session has open and how that one ends: a key names it, so what was meant for a closed project never
//! lands in the one that takes its place ([crate::working]).

use crate::state::Session;
use futures_channel::oneshot;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use sw_actors::{Nth, ProjectKey};
use sw_session_host::lock::locked;

/// Which project of its session is open, whether it closes, and who waits for its end.
#[derive(Debug, Default)]
pub(crate) struct Standing {
    nth: AtomicU32,
    /// The closes that run: nothing binds to the project meanwhile.
    closing: AtomicU32,
    /// Each resolves as the project ends; one per call that runs on a device, gone with it.
    ends: Mutex<Vec<oneshot::Sender<()>>>,
}

/// A close of a session's project that runs; dropped, the project is open again, or the one that took its place.
pub(crate) struct Closes(Arc<Session>);

impl Drop for Closes {
    fn drop(&mut self) {
        self.0.standing.closing.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Session {
    /// The project the session has open now.
    pub(crate) fn key(&self) -> ProjectKey {
        ProjectKey {
            session: self.id,
            nth: Nth(self.standing.nth.load(Ordering::Acquire)),
        }
    }

    /// Whether its project closes: no program is bound to it then.
    pub(crate) fn is_closing(&self) -> bool {
        self.standing.closing.load(Ordering::Acquire) != 0
    }

    /// Lets nothing bind to the project until the answer drops.
    pub(crate) fn closes(self: &Arc<Self>) -> Closes {
        self.standing.closing.fetch_add(1, Ordering::AcqRel);
        Closes(Arc::clone(self))
    }

    /// Ends the project: its key names nothing from here on, and what waits for its end hears of it. The key it had.
    pub(crate) fn end_project(&self) -> ProjectKey {
        let mut ends = locked(&self.standing.ends);
        let nth = self.standing.nth.fetch_add(1, Ordering::AcqRel);
        ends.clear();
        ProjectKey { session: self.id, nth: Nth(nth) }
    }

    /// Waits until the project `key` ends; at once when it did.
    pub(crate) fn ended(&self, key: ProjectKey) -> impl Future<Output = ()> + Send + use<> {
        let waits = {
            let mut ends = locked(&self.standing.ends);
            (self.key() == key).then(|| {
                ends.retain(|end| !end.is_canceled());
                let (end, waits) = oneshot::channel();
                ends.push(end);
                waits
            })
        };
        async move {
            if let Some(waits) = waits {
                // the sender is only dropped, never used
                let _ended = waits.await;
            }
        }
    }
}
