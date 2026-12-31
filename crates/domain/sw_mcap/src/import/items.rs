//! The items of a track while they are written.

use eventfull_reader_module::EventItems;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};
use ww_tape::TrackNum;

/// Counts one more.
pub(super) fn count(items: &mut Count<Item, u64>) {
    *items = Count::new(items.get().saturating_add(1));
}

/// A track that is written.
#[derive(Debug)]
pub(super) struct Lane {
    /// Its number, from 1 once all tracks are found.
    pub(super) number: TrackNum,
    pub(super) label: String,
    /// Where the last item begins.
    last: Nanos<i64>,
    /// The state that lasts still: since when, and its item.
    open: Option<(Nanos<i64>, Vec<u8>)>,
    piece: EventItems,
}

impl Lane {
    pub(super) fn new(label: String) -> Self {
        Self {
            // until all are found and numbered
            number: TrackNum::MIN,
            label,
            last: Nanos::new(0),
            open: None,
            piece: EventItems::default(),
        }
    }

    /// `at`, or the time of the last item where that is later, which `late` counts.
    fn in_order(&mut self, at: Nanos<i64>, late: &mut Count<Item, u64>) -> Nanos<i64> {
        if at < self.last {
            count(late);
        }
        self.last = self.last.max(at);
        self.last
    }

    fn push(&mut self, (start, end): (Nanos<i64>, Nanos<i64>), item: &[u8]) {
        self.piece.starts.push(start.get());
        self.piece.ends.push(end.get());
        self.piece.flags.push(0);
        self.piece
            .lengths
            .push(u32::try_from(item.len()).expect("an item holds a value, or texts that are cut"));
        self.piece.payload.extend_from_slice(item);
    }

    /// Adds `item` as an instant.
    pub(super) fn instant(&mut self, at: Nanos<i64>, item: &[u8], late: &mut Count<Item, u64>) {
        let at = self.in_order(at, late);
        self.push((at, at), item);
    }

    /// Says that the state `item` holds from `at` on.
    pub(super) fn state(&mut self, at: Nanos<i64>, item: &[u8], late: &mut Count<Item, u64>) {
        let at = self.in_order(at, late);
        if self.open.as_ref().is_some_and(|(_, held)| held == item) {
            return;
        }
        if let Some((since, held)) = self.open.replace((at, item.to_vec())) {
            self.push((since, at), &held);
        }
    }

    /// Ends the state that lasts still, at `at` or where it was last told.
    pub(super) fn close(&mut self, at: Nanos<i64>) {
        if let Some((since, held)) = self.open.take() {
            self.push((since, at.max(self.last)), &held);
        }
    }

    /// The bytes of the items that are not written yet, with their times and lengths.
    pub(super) fn waiting(&self) -> Bytes<u64> {
        // two times, the flags and the length
        Bytes::new((self.piece.payload.len() + self.piece.starts.len() * 24) as u64)
    }

    /// Takes the items that are not written yet.
    pub(super) fn take(&mut self) -> EventItems {
        core::mem::take(&mut self.piece)
    }
}
