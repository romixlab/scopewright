//! The values the open panels follow now, on tracks of a store in memory that forgets (REC-25).
//!
//! [Live] is one store per open project, on its session's clock, bounded in bytes: past them the oldest values go. It is
//! never spilled, never saved and no recording. Its tracks are defined as those of a recording are, so they are decoded,
//! named and coloured the same way. Each panel gives the changes it follows to a [Feeder] before its model reads them:
//! the device is asked nothing more. Of the feeders of one value the one that asked for the shortest time between two
//! values writes; when it is dropped, the next goes on.

mod clock;
mod feeder;
mod items;
pub mod own;
mod pace;
mod runs;
mod track;

use items::{FeederId, Items};
use std::sync::{Arc, Mutex, MutexGuard};
use sw_capture::eventfull_store::{LaneTrack, MEMORY_BYTES_MIN};
use sw_capture::{CaptureError, Captures};
use sw_device_capture::Now;
use sw_session_clock::SessionClock;
use ww_si::units::{Byte, Item};
use ww_si::{Count, Millis};

pub use feeder::{Feeder, OwnValue};

/// Most values followed live at once in one project.
pub const LIVE_TRACKS_MAX: Count<Item, u16> = Count::new(256);
/// The longest span the app promises to hold: 64 values of 20 readings a second need 32 MiB for it.
pub const SPAN_MAX: Millis<u32> = Millis::new(120_000);

/// A value that is followed live: an item of the device under a role, or one its panel makes itself.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LiveItem {
    /// The device's role: `portwright0`.
    pub role: String,
    /// The item's full name: `meter.reading`.
    pub name: String,
}

/// A value cannot be followed live.
#[derive(Debug)]
pub enum LiveError {
    /// As many values as may be are followed already.
    TooMany {
        /// [LIVE_TRACKS_MAX].
        max: Count<Item, u16>,
    },
    /// The device's API has no property of that name that could be a track.
    NoTrack(LiveItem),
    /// The store could not be made, or refused the track or a value.
    Store(CaptureError),
}

impl core::fmt::Display for LiveError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::TooMany { max } => write!(f, "{} values are followed already. Close a panel.", max.get()),
            Self::NoTrack(LiveItem { role, name }) => write!(f, "{role} has no value {name} to draw over time."),
            Self::Store(_) => f.write_str("The app cannot keep live values."),
        }
    }
}

impl core::error::Error for LiveError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            Self::TooMany { .. } | Self::NoTrack(_) => None,
        }
    }
}

impl From<CaptureError> for LiveError {
    fn from(error: CaptureError) -> Self {
        Self::Store(error)
    }
}

/// The live values of one open project. A clone is the same store.
#[derive(Clone)]
pub struct Live {
    captures: Captures,
    /// Locked for one value or one question at a time. The store takes its own locks after it, and never calls back.
    items: Arc<Mutex<Items>>,
}

impl Live {
    /// An empty store of at most `bytes_max`, or of the least a store takes where that is more, on the clock `clock` of a
    /// session.
    ///
    /// # Errors
    ///
    /// [LiveError::Store] when the store cannot be made.
    pub fn new(bytes_max: Count<Byte, u64>, clock: SessionClock) -> Result<Self, LiveError> {
        let bytes_max = Count::new(bytes_max.get().max(MEMORY_BYTES_MIN));
        let captures = Captures::in_memory_up_to(bytes_max, clock)?;
        let items = Arc::new(Mutex::new(Items::new(captures.clone())));
        Ok(Self { captures, items })
    }

    /// These values, how far each is behind measured from now on (REC-26), `now` telling the session's time. The store's
    /// [Captures::delays] tells it.
    #[must_use]
    pub fn timed(self, now: Now) -> Self {
        self.items().now = Some(now);
        self
    }

    /// The store, for what reads it. Nothing but this crate writes it.
    pub fn captures(&self) -> &Captures {
        &self.captures
    }

    /// A feeder for a panel of the device under `role`, which gets a value at most each `every`.
    pub fn follow(&self, role: &str, every: Millis<u32>) -> Feeder {
        Feeder::new(self.clone(), role, every)
    }

    /// The track of `item`; `None` before its first value, and once nothing follows it any more. An item goes on on its
    /// track, but gets another when its device comes back with another API.
    pub fn track(&self, item: &LiveItem) -> Option<LaneTrack> {
        self.items().track(item)
    }

    /// Why `item` has no track although a feeder got values of it.
    pub fn refused(&self, item: &LiveItem) -> Option<Arc<LiveError>> {
        self.items().refused(item)
    }

    /// The items, locked.
    fn items(&self) -> MutexGuard<'_, Items> {
        self.items.lock().expect("a panic while a value was written poisoned it")
    }

    /// The feeder `id` is dropped.
    fn leave(&self, id: FeederId) {
        // a feeder may be dropped while a panic unwinds, and a second panic would end the process
        if let Ok(mut items) = self.items.lock() {
            items.leave(id);
        }
    }
}
