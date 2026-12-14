//! The fake's consoles: streams of what a test feeds them.

use crate::ReceivedOwned;
use crate::feed::{fed, room};
use crate::local::Console;
use tokio::sync::watch;
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ErrorKind, ItemStream};
use wire_weaver::stream::{Cursor, Positioned};
use ww_si::Timed;

/// The consoles a fake has.
pub const CONSOLES: usize = 2;

/// One console of the fake. Each of its streams sends every item it was fed, from the first on, whenever it is opened,
/// then waits for more; it ends once the fake is dropped.
#[derive(Debug, Default)]
pub struct FakeConsole {
    received: watch::Sender<Vec<ReceivedOwned>>,
    level: watch::Sender<Vec<Timed<bool>>>,
}

impl FakeConsole {
    /// Receives a chunk of `text`; chunks are numbered from 0.
    ///
    /// # Panics
    ///
    /// Past [FED_MAX](crate::FED_MAX) chunks.
    pub fn receive(&self, text: &str) {
        self.received.send_modify(|fed| {
            let number = u32::try_from(room(fed)).expect("FED_MAX fits u32");
            fed.push(ReceivedOwned { number, text: text.to_owned() });
        });
    }

    /// Changes the line's level, at a time of the device's clock.
    ///
    /// # Panics
    ///
    /// Past [FED_MAX](crate::FED_MAX) changes.
    pub fn change(&self, level: Timed<bool>) {
        self.level.send_modify(|fed| {
            room(fed);
            fed.push(level);
        });
    }
}

impl Console for &FakeConsole {
    async fn received(&self, _cx: &CallContext) -> Result<ItemStream<ReceivedOwned>, Error> {
        Ok(fed(&self.received))
    }

    async fn level(&self, _cx: &CallContext) -> Result<ItemStream<Timed<bool>>, Error> {
        Ok(fed(&self.level))
    }

    // TODO(TL-3): serve the bytes counted once a request by path opens them.
    async fn bytes(&self, _cx: &CallContext) -> Result<ItemStream<Positioned<u8>>, Error> {
        Err(ErrorKind::Unimplemented.into())
    }

    async fn bytes_resume(&self, _cx: &CallContext, _cursor: Cursor) -> Result<ItemStream<Positioned<u8>>, Error> {
        Err(ErrorKind::Unimplemented.into())
    }
}
