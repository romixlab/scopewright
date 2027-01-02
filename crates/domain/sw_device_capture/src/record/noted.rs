//! What a lane notes of the items it writes for the [Meter] of its delay (REC-26): the newest of a turn, in a few words, and
//! a sample of it once in a while.

use super::Now;
use eventfull_time::Tick;
use sw_clock::DeviceClock;
use sw_delay::{Meter, Sample, Taken};

/// The newest item a turn wrote.
#[derive(Clone, Copy)]
struct Newest {
    arrived: Tick,
    /// Where it ends: the device had it whole then.
    end: Tick,
    /// Its place is the device's time on a clock that was read.
    on_device: bool,
}

/// The notes of one lane.
pub(super) struct Noted {
    /// `None` for a lane whose delay nobody measures.
    meter: Option<Meter>,
    /// Whether the item being written stands at the device's time.
    on_device: bool,
    newest: Option<Newest>,
}

impl Noted {
    pub(super) fn new(meter: Option<Meter>) -> Self {
        Self { meter, on_device: false, newest: None }
    }

    /// An item comes: its place is its arrival until [Self::placed].
    pub(super) fn arrives(&mut self) {
        self.on_device = false;
    }

    /// The item got its place, `on_device`: by the device's clock as it was read, not by its arrival.
    pub(super) fn placed(&mut self, on_device: bool) {
        self.on_device = on_device;
    }

    /// The item that came at `arrived` was written, up to `end`.
    pub(super) fn wrote(&mut self, end: Tick, arrived: Tick) {
        self.newest = Some(Newest { arrived, end, on_device: self.on_device });
    }

    /// A turn ended, its device's `clock` as last read: a sample of its newest item, when one is due.
    pub(super) fn turned(&mut self, clock: Option<DeviceClock>, now: &Now) {
        let Some(newest) = self.newest.take() else { return };
        let Some(meter) = self.meter.as_mut().filter(|meter| meter.is_due(newest.arrived)) else {
            return;
        };
        let taken = clock.filter(|_| newest.on_device);
        meter.take(Sample {
            taken: taken.map(|clock| Taken { at: newest.end, error: clock.error() }),
            arrived: newest.arrived,
            stored: now(),
            at: newest.end,
        });
    }
}
