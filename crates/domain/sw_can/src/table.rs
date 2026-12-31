//! The frames of a bus as the panel's table holds them (CAN-5): the last ones as they came, and one row per identifier with
//! its count, period and last data, the bytes that changed marked.
//!
//! Its rows are chosen by a [Filter] and stand in an [Order]. A [FrameTable] is given each frame once and every loss; nothing here reads a clock or a bus.

use core::cmp::Reverse;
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

/// The place of a frame or a loss among all that came: it stays the same while older ones go, and is never used again, also
/// not after the table was cleared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place(u64);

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
    /// The frame before the last one; `None` after one frame.
    pub before: Option<FrameOwned>,
    /// The place of the last frame that was not as the one before it; the first frame of an identifier is one.
    pub changed_in: Place,
    /// When that frame was received; `None` without times.
    pub changed_at: Option<Nanos<i64>>,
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

    /// The byte `at` of the frame before the last one; `None` when there was none.
    #[must_use]
    pub fn byte_before(&self, at: usize) -> Option<u8> {
        self.before.as_ref()?.data.get(at).copied()
    }
}

/// Which identifiers have a row shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    /// What the identifier in hex or the name of its message holds, in any case; empty for all.
    pub text: String,
    /// The least identifier, whichever its length; `None` for no limit.
    pub from: Option<u32>,
    /// The greatest identifier; `None` for no limit.
    pub to: Option<u32>,
}

impl Filter {
    /// Whether `id` lies in the range.
    fn has_in_range(&self, id: CanId) -> bool {
        self.from.is_none_or(|from| id.raw() >= from) && self.to.is_none_or(|to| id.raw() <= to)
    }
}

/// How the rows of the identifiers stand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Order {
    /// The 11-bit identifiers first, each kind by its number.
    #[default]
    Identifier,
    /// The one with the most frames first.
    Count,
    /// The shortest period first, those without one last.
    Period,
    /// The one whose data changed last first.
    Change,
}

/// The frames of one bus since the table was cleared.
#[derive(Debug, Clone, Default)]
pub struct FrameTable {
    recent: VecDeque<Entry>,
    /// The place of the oldest entry kept, or of the next one when none is.
    first: Place,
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
        let (id, place) = (came.frame.id, self.next());
        let is_known = self.since_loss.contains_key(&id);
        if let Some(row) = self.rows.get_mut(&id) {
            let apart = came.at.zip(row.last.at).and_then(|(now, before)| now.get().checked_sub(before.get()));
            let apart = apart.and_then(|apart| u64::try_from(apart).ok());
            row.count = Count::new(row.count.get().saturating_add(1));
            row.period = apart.filter(|_| is_known).map(Duration::from_nanos);
            row.changed = changed(&row.last.frame.data, &came.frame.data);
            if row.last.frame != came.frame {
                (row.changed_in, row.changed_at) = (place, came.at);
            }
            row.before = Some(core::mem::replace(&mut row.last, came.clone()).frame);
            self.since_loss.insert(id, ());
        } else if self.rows.len() < IDENTIFIERS_MAX.get() as usize {
            let row = Row {
                count: Count::new(1),
                period: None,
                last: came.clone(),
                before: None,
                changed_in: place,
                changed_at: came.at,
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
            self.first = Place(self.first.0.saturating_add(1));
        }
        self.recent.push_back(entry);
    }

    /// The place of the entry that comes next.
    fn next(&self) -> Place {
        Place(self.first.0.saturating_add(self.recent.len() as u64))
    }

    /// The place of the oldest entry kept, or of the next one when none is.
    #[must_use]
    pub const fn first(&self) -> Place {
        self.first
    }

    /// Where the entry of `place` stands in [Self::recent]; `None` once it is gone.
    #[must_use]
    pub fn position(&self, place: Place) -> Option<usize> {
        let at = usize::try_from(place.0.checked_sub(self.first.0)?).ok()?;
        (at < self.recent.len()).then_some(at)
    }

    /// The entry at the position `at` of [Self::recent] with its place, found without a walk through the others.
    #[must_use]
    pub fn entry(&self, at: usize) -> Option<(Place, &Entry)> {
        Some((Place(self.first.0.saturating_add(at as u64)), self.recent.get(at)?))
    }

    /// The last frames and losses, the oldest first.
    pub fn recent(&self) -> impl DoubleEndedIterator<Item = &Entry> + ExactSizeIterator {
        self.recent.iter()
    }

    /// The row of each identifier: the 11-bit ones first, each kind by its number.
    pub fn rows(&self) -> impl Iterator<Item = (&CanId, &Row)> {
        self.rows.iter()
    }

    /// The row of `id`; `None` while it had no frame.
    #[must_use]
    pub fn row(&self, id: CanId) -> Option<&Row> {
        self.rows.get(&id)
    }

    /// The rows that `filter` lets through, in `order`; `name` gives the name of an identifier's message, empty for none.
    pub fn listed<'n>(&self, filter: &Filter, order: Order, name: impl Fn(CanId) -> &'n str) -> Vec<(CanId, &Row)> {
        let text = filter.text.trim().to_lowercase();
        let has_text =
            |id: CanId| text.is_empty() || crate::id_text(id).to_lowercase().contains(&text) || name(id).to_lowercase().contains(&text);
        let rows = self.rows.iter().map(|(id, row)| (*id, row));
        let mut listed: Vec<_> = rows.filter(|(id, _)| filter.has_in_range(*id) && has_text(*id)).collect();
        // each sort is stable, so equal rows stand by their identifiers
        match order {
            Order::Identifier => {}
            Order::Count => listed.sort_by_key(|(_, row)| Reverse(row.count.get())),
            Order::Period => listed.sort_by_key(|(_, row)| (row.period.is_none(), row.period)),
            Order::Change => listed.sort_by_key(|(_, row)| Reverse(row.changed_in)),
        }
        listed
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

    /// Begins anew; no [Place] is used again.
    pub fn clear(&mut self) {
        let first = self.next();
        *self = Self { first, ..Self::default() };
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

    #[test]
    fn a_row_keeps_the_bytes_before_and_when_they_changed() {
        let mut table = FrameTable::default();
        for frame in [came(0, 1, &[1, 2]), came(5, 1, &[1, 3]), came(10, 1, &[1, 3])] {
            table.push(frame);
        }
        let (_, row) = table.rows().next().expect("a row");
        assert_eq!((row.changed, row.changed_at), (0, Some(Nanos::new(5))), "the last frame was as the one before");
        table.push(came(15, 1, &[7]));
        let (_, row) = table.rows().next().expect("a row");
        assert_eq!((row.byte_before(0), row.byte_before(1), row.byte_before(2)), (Some(1), Some(3), None));
        assert_eq!((row.changed, row.changed_at), (1, Some(Nanos::new(15))));
    }

    /// The identifiers `filter` lets through, in `order`.
    fn listed(table: &FrameTable, filter: &Filter, order: Order) -> Vec<u32> {
        let name = |id: CanId| if id.raw() == 0x20 { "Engine" } else { "" };
        table.listed(filter, order, name).iter().map(|(id, _)| id.raw()).collect()
    }

    #[test]
    fn the_rows_stand_in_the_order_asked_for() {
        let mut table = FrameTable::default();
        for frame in [
            came(0, 0x10, &[1]),
            came(1, 0x30, &[1]),
            came(2, 0x20, &[1]),
            came(7, 0x20, &[2]),
            came(10, 0x10, &[1]),
            came(20, 0x10, &[1]),
        ] {
            table.push(frame);
        }
        let by = |order| listed(&table, &Filter::default(), order);
        assert_eq!(by(Order::Identifier), [0x10, 0x20, 0x30]);
        assert_eq!(by(Order::Count), [0x10, 0x20, 0x30]);
        assert_eq!(by(Order::Period), [0x20, 0x10, 0x30], "one without a period is last");
        assert_eq!(by(Order::Change), [0x20, 0x30, 0x10]);
    }

    #[test]
    fn a_filter_takes_a_text_and_a_range() {
        let mut table = FrameTable::default();
        for id in [0x10, 0x1A, 0x20] {
            table.push(came(0, id, &[]));
        }
        let with = |text: &str, from, to| listed(&table, &Filter { text: text.to_owned(), from, to }, Order::Identifier);
        assert_eq!(with(" 1a ", None, None), [0x1A]);
        assert_eq!(with("ENG", None, None), [0x20]);
        assert_eq!(with("", Some(0x1A), None), [0x1A, 0x20]);
        assert_eq!(with("", Some(0x10), Some(0x1A)), [0x10, 0x1A]);
        assert!(with("eng", None, Some(0x1A)).is_empty(), "both hold");
    }

    #[test]
    fn a_place_stays_while_older_entries_go_and_is_never_used_again() {
        let mut table = FrameTable::default();
        for at in 0..i64::from(RECENT_MAX.get()) {
            table.push(came(at, 1, &[]));
        }
        let (place, entry) = table.entry(5).expect("an entry");
        let entry = entry.clone();
        table.lost(Count::new(1));
        table.push(came(-1, 1, &[]));
        assert_eq!(table.position(place), Some(3));
        assert_eq!(table.entry(3), Some((place, &entry)));
        table.clear();
        table.push(came(0, 1, &[]));
        assert_eq!(table.position(place), None);
        assert!(table.first() > place);
    }
}
