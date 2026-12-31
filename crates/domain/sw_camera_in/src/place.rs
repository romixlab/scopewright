//! Where the recording of a camera goes.

use sw_capture::{Captures, ClockKey, RunId, Tick, TickSpan};

/// Where the runs of one recording of a camera go.
pub trait Place: Send {
    /// The captures its run goes into.
    fn captures(&self) -> &Captures;

    /// What tells its run from the others.
    fn nonce(&self) -> u64;

    /// The clock its run counts on: nanoseconds of the time of day.
    fn clock(&self) -> ClockKey;

    /// The time now on that clock.
    fn now(&self) -> Tick;

    /// Shows `run` while it records.
    fn show(&self, run: RunId);

    /// Puts the run that ended onto the tape; `None` where no frame came.
    fn put(&self, wrote: Option<(RunId, TickSpan)>);

    /// The place of the next run of the same recording; `None` once there is none.
    fn again(&self) -> Option<Box<dyn Place>>;

    /// Has the recording go on by itself once an unplugged camera is back.
    fn goes_on(&self);

    /// Whether it does: a person may have chosen otherwise since.
    fn may_go_on(&self) -> bool;

    /// Tells the camera as awaited, on the lanes of `run`, until the answer drops.
    fn wait(&self, run: Option<RunId>) -> Box<dyn Send>;

    /// Ends the recording, where the camera ended by itself.
    fn ended(&self);
}

#[cfg(not(target_arch = "wasm32"))]
impl<H: sw_recording::RecordHost> Place for sw_recording::outside::OutsidePlace<H> {
    fn captures(&self) -> &Captures {
        Self::captures(self)
    }

    fn nonce(&self) -> u64 {
        Self::nonce(self)
    }

    fn clock(&self) -> ClockKey {
        Self::clock(self)
    }

    fn now(&self) -> Tick {
        Self::now(self)
    }

    fn show(&self, run: RunId) {
        Self::show(self, run);
    }

    fn put(&self, wrote: Option<(RunId, TickSpan)>) {
        Self::put(self, wrote);
    }

    fn again(&self) -> Option<Box<dyn Place>> {
        Some(Box::new(Self::again(self)?))
    }

    fn goes_on(&self) {
        Self::goes_on(self);
    }

    fn may_go_on(&self) -> bool {
        Self::may_go_on(self)
    }

    fn wait(&self, run: Option<RunId>) -> Box<dyn Send> {
        Box::new(Self::wait(self, run))
    }

    fn ended(&self) {
        Self::ended(self);
        self.changed();
    }
}
