//! Who draws again after an answer: the windows whose lanes are shown by looks, or dimmed by filters (TL-380).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};
use sw_session_host::lock::locked;

/// What draws a window again.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// The windows to draw again.
#[derive(Default)]
pub struct Wakes(Mutex<Listeners>);

#[derive(Default)]
struct Listeners {
    next: u64,
    by_number: BTreeMap<u64, Wake>,
}

/// A window is drawn again after answers for as long as this lives.
pub struct Listening {
    of: Weak<Wakes>,
    number: u64,
}

impl Drop for Listening {
    fn drop(&mut self) {
        let Some(of) = self.of.upgrade() else { return };
        let gone = locked(&of.0).by_number.remove(&self.number);
        // what it holds may take the lock of a window, so it goes without this one
        drop(gone);
    }
}

impl Wakes {
    /// Runs `wake` after each [Self::wake], until the [Listening] is dropped.
    pub fn listen(self: &Arc<Self>, wake: Wake) -> Listening {
        let mut listeners = locked(&self.0);
        let number = listeners.next;
        listeners.next = number.wrapping_add(1);
        listeners.by_number.insert(number, wake);
        Listening { of: Arc::downgrade(self), number }
    }

    /// Draws the windows again.
    pub fn wake(&self) {
        let wakes: Vec<Wake> = locked(&self.0).by_number.values().cloned().collect();
        for wake in wakes {
            wake();
        }
    }
}
