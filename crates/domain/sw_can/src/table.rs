//! The frames of a bus as the panel's table holds them (CAN-5): the last ones as they came, and one row per identifier with
//! its count, period and last data, the bytes that changed marked.
//!
//! A [FrameTable] is given each frame once and every loss; nothing here reads a clock or a bus.

use core::time::Duration;
use std::collections::{BTreeMap, VecDeque};
use ww_can_bus::{CanId, FrameOwned};
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Most frames kept as they came; the oldest go first.
pub const RECENT_MAX: Count<Item, u32> = Count::new(20_000);
/// Most identifiers with a row of their own: as many as a bus with only 11-bit identifiers has, and twice as many again.
pub const IDENTIFIERS_MAX: Count<Item, u32> = Count::new(6_144);

/// A frame as it came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Came {
    /// When it was received, on the device's clock; `None` from a device that tells no time.
    pub at: Option<Nanos<i64>>,
    pub frame: FrameOwned,
}

/// What the table shows in the order it happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A frame.
    Frame(Came),
    /// So many frames were lost here.
    Lost(Count<Item, u64>),
}

/// The row of an identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// How many frames it had.
    pub count: Count<Item, u64>,
    /// The time between its last two frames; `None` after one frame, without times, and after a loss, as one may have been among the
    /// lost ones.
    pub period: Option<Duration>,
    /// Its last frame.
    pub last: Came,
    /// The bytes of the last frame that differ from the frame before, a bit each, byte 0 the lowest. A byte the frame
    /// before did not have counts as changed.
    pub changed: u64,
}

impl Row {
    /// Whether the byte `at` of the last frame changed.
    #[must_use]
    pub fn is_changed(&self, at: usize) -> bool {
        u32::try_from(at).ok().and_then(|at| self.changed.checked_shr(at)).is_some_and(|bits| bits & 1 == 1)
    }
}

/// The frames of one bus since the table was cleared.
#[derive(Debug, Clone, Default)]
pub struct FrameTable {
    recent: VecDeque<Entry>,
    rows: BTreeMap<CanId, Row>,
    /// Frames whose identifier found no room.
    unlisted: u64,
    lost: u64,
    /// The identifiers seen since the last loss: the period of another is not known yet.
    since_loss: BTreeMap<CanId, ()>,
}

impl FrameTable {
    /// Takes the next frame.
    pub fn push(&mut self, came: Came) {
        let id = came.frame.id;
        let is_known = self.since_loss.contains_key(&id);
        if let Some(row) = self.rows.get_mut(&id) {
            let apart = came.at.zip(row.last.at).and_then(|(now, before)| now.get().checked_sub(before.get()));
            let apart = apart.and_then(|apart| u64::try_from(apart).ok());
            row.count = Count::new(row.count.get().saturating_add(1));
            row.period = apart.filter(|_| is_known).map(Duration::from_nanos);
            row.changed = changed(&row.last.frame.data, &came.frame.data);
            row.last = came.clone();
            self.since_loss.insert(id, ());
        } else if self.rows.len() < IDENTIFIERS_MAX.get() as usize {
            let row = Row {
                count: Count::new(1),
                period: None,
                last: came.clone(),
                changed: 0,
            };
            self.rows.insert(id, row);
            self.since_loss.insert(id, ());
        } else {
            self.unlisted = self.unlisted.saturating_add(1);
        }
        self.keep(Entry::Frame(came));
    }

    /// Notes that `count` frames were lost after the last one.
    pub fn lost(&mut self, count: Count<Item, u64>) {
        self.lost = self.lost.saturating_add(count.get());
        self.since_loss.clear();
        self.keep(Entry::Lost(count));
    }

    fn keep(&mut self, entry: Entry) {
        if self.recent.len() >= RECENT_MAX.get() as usize {
            self.recent.pop_front();
        }
        self.recent.push_back(entry);
    }

    /// The last frames and losses, the oldest first.
    pub fn recent(&self) -> impl DoubleEndedIterator<Item = &Entry> + ExactSizeIterator {
        self.recent.iter()
    }

    /// The row of each identifier: the 11-bit ones first, each kind by its number.
    pub fn rows(&self) -> impl Iterator<Item = (&CanId, &Row)> {
        self.rows.iter()
    }

    /// How many frames were lost.
    #[must_use]
    pub const fn lost_count(&self) -> Count<Item, u64> {
        Count::new(self.lost)
    }

    /// How many frames have an identifier that found no room among [IDENTIFIERS_MAX]. The table says so.
    #[must_use]
    pub const fn unlisted(&self) -> Count<Item, u64> {
        Count::new(self.unlisted)
    }

    /// Begins anew.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// The bytes of `now` that differ from `before`, a bit each.
fn changed(before: &[u8], now: &[u8]) -> u64 {
    let differs = |(at, byte): (usize, &u8)| before.get(at) != Some(byte);
    // a frame has at most 64 bytes
    now.iter()
        .enumerate()
        .take(64)
        .filter(|each| differs(*each))
        .fold(0, |bits, (at, _)| bits | 1 << at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn came(at: i64, id: u16, data: &[u8]) -> Came {
        let id = CanId::standard(id).expect("11 bits");
        Came {
            at: Some(Nanos::new(at)),
            frame: crate::data_frame(id, data).expect("a frame"),
        }
    }

    #[test]
    fn an_identifier_has_its_count_its_period_and_the_bytes_that_changed() {
        let mut table = FrameTable::default();
        for frame in [came(0, 1, &[1, 2]), came(5, 2, &[]), came(10, 1, &[1, 3, 4])] {
            table.push(frame);
        }
        let (_, row) = table.rows().next().expect("two rows");
        assert_eq!((row.count.get(), row.period, row.changed), (2, Some(Duration::from_nanos(10)), 0b110));
        assert!(!row.is_changed(0) && row.is_changed(1) && row.is_changed(2) && !row.is_changed(64));
        assert_eq!(table.recent().len(), 3);
    }

    #[test]
    fn a_loss_stands_among_the_frames_and_hides_the_period() {
        let mut table = FrameTable::default();
        table.push(came(0, 1, &[]));
        table.lost(Count::new(3));
        table.push(came(10, 1, &[]));
        assert_eq!(table.rows().next().expect("a row").1.period, None);
        table.push(came(20, 1, &[]));
        assert_eq!(table.rows().next().expect("a row").1.period, Some(Duration::from_nanos(10)));
        assert_eq!(table.recent().nth(1), Some(&Entry::Lost(Count::new(3))));
        assert_eq!(table.lost_count(), Count::new(3));
    }
}
