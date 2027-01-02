//! How much memory the copy of a span takes for the items it holds at one time.

use sw_reader::PlacedItem;
use sw_session_host::calls::invalid;
use sw_settings::Bytes;
use sw_track_reads::Reply;

/// Room for items held at one time.
#[derive(Debug)]
pub(super) struct Room {
    max: Bytes,
    left: Bytes,
}

impl Room {
    /// For at most `max` bytes.
    pub(super) fn new(max: Bytes) -> Self {
        Self { max, left: max }
    }

    /// Takes what `item` needs in memory.
    ///
    /// # Errors
    ///
    /// An invalid argument once the items held take more than there is room for.
    pub(super) fn take(&mut self, item: &PlacedItem) -> Reply<()> {
        let needs = Bytes::new(size_of::<PlacedItem>().saturating_add(item.payload.len()) as u64);
        let left = self.left.get().checked_sub(needs.get());
        self.left = Bytes::new(
            left.ok_or_else(|| invalid(0, &format!("items of one time take over {} MiB: name fewer tracks", self.max.get() >> 20)))?,
        );
        Ok(())
    }

    /// The items held are let go.
    pub(super) fn clear(&mut self) {
        self.left = self.max;
    }
}
