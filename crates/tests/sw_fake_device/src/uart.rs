//! The fake's UARTs: streams of what a test feeds them.

use crate::ReceivedOwned;
use crate::local::Uart;
use futures_lite::stream;
use tokio::sync::watch;
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ErrorKind, ItemStream, item_stream};
use wire_weaver::stream::{Cursor, Positioned};
use ww_si::Timed;

/// The UARTs a fake has.
pub const UARTS: usize = 2;

/// Most items one stream of a UART is fed; a test that feeds more panics.
pub const FED_MAX: usize = 4_096;

/// One UART of the fake. Each of its streams sends every item it was fed, from the first on, whenever it is opened,
/// then waits for more; it ends once the fake is dropped.
#[derive(Debug, Default)]
pub struct FakeUart {
    received: watch::Sender<Vec<ReceivedOwned>>,
    level: watch::Sender<Vec<Timed<bool>>>,
}

impl FakeUart {
    /// Receives a chunk of `text`; chunks are numbered from 0.
    ///
    /// # Panics
    ///
    /// Past [FED_MAX] chunks.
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
    /// Past [FED_MAX] changes.
    pub fn change(&self, level: Timed<bool>) {
        self.level.send_modify(|fed| {
            room(fed);
            fed.push(level);
        });
    }
}

/// The number of items fed, with room for one more.
fn room<T>(fed: &[T]) -> usize {
    assert!(fed.len() < FED_MAX, "a test feeds a stream at most {FED_MAX} items");
    fed.len()
}

/// Every item fed, from the first on, then each new one, until the sender is gone.
fn fed<T: Clone + Send + Sync + 'static>(items: &watch::Sender<Vec<T>>) -> ItemStream<T> {
    item_stream(stream::unfold((items.subscribe(), 0), |(mut items, sent)| async move {
        loop {
            let next = items.borrow_and_update().get(sent).cloned();
            if let Some(item) = next {
                return Some((Ok(item), (items, sent + 1)));
            }
            items.changed().await.ok()?;
        }
    }))
}

impl Uart for &FakeUart {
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
