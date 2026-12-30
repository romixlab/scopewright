//! The fake's streams: each sends every item a test fed it, from the first on, then each new one.

use futures_lite::stream;
use tokio::sync::watch;
use wire_weaver::call::{ItemStream, item_stream};

/// Most items one stream is fed; a test that feeds more panics.
pub const FED_MAX: usize = 4_096;

/// The number of items fed, with room for one more.
///
/// # Panics
///
/// When a test fed [FED_MAX] items already.
pub fn room<T>(fed: &[T]) -> usize {
    assert!(fed.len() < FED_MAX, "a test feeds a stream at most {FED_MAX} items");
    fed.len()
}

/// Every item fed, from the first on, then each new one, until the sender is gone.
pub(crate) fn fed<T: Clone + Send + Sync + 'static>(items: &watch::Sender<Vec<T>>) -> ItemStream<T> {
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
