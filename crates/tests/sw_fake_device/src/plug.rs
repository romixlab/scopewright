//! The fake's USB plug: its power cycles, and the streams of what a test sets.

use crate::local::Plug;
use crate::{Cycles, PortState};
use sw_fake_streams::{fed, room};
use tokio::sync::watch;
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ItemStream};
use ww_si::prefix::Milli;
use ww_si::units::Ampere;
use ww_si::{Fixed, Millis};

/// The plug of the fake. Its streams send every item they were fed, as those of [FakeConsole](crate::FakeConsole).
#[derive(Debug, Default)]
pub struct FakePlug {
    pub(crate) cycles: Cycles,
    current: watch::Sender<Vec<Fixed<Ampere, Milli, i32>>>,
    port: watch::Sender<Vec<PortState>>,
}

impl FakePlug {
    /// Measures `current`.
    ///
    /// # Panics
    ///
    /// Past [FED_MAX](crate::FED_MAX) samples.
    pub fn measure(&self, current: Fixed<Ampere, Milli, i32>) {
        self.current.send_modify(|fed| {
            room(fed);
            fed.push(current);
        });
    }

    /// Brings the port into `state`.
    ///
    /// # Panics
    ///
    /// Past [FED_MAX](crate::FED_MAX) changes.
    pub fn bring(&self, state: PortState) {
        self.port.send_modify(|fed| {
            room(fed);
            fed.push(state);
        });
    }
}

impl Plug for &FakePlug {
    async fn vbus_cycle(&self, cx: &CallContext, off: Millis<u32>) -> Result<bool, Error> {
        self.cycles.run(cx, off)
    }

    async fn read_vbus(&self, _cx: &CallContext) -> Result<bool, Error> {
        Ok(true)
    }

    async fn current(&self, _cx: &CallContext) -> Result<ItemStream<Fixed<Ampere, Milli, i32>>, Error> {
        Ok(fed(&self.current))
    }

    async fn port(&self, _cx: &CallContext) -> Result<ItemStream<PortState>, Error> {
        Ok(fed(&self.port))
    }
}
