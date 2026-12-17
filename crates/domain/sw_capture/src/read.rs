//! Reading one track of a run: its final chunks, its open items, and the late ones its backfill run holds, in order of
//! start.

use crate::{Tick, TrackId};
use core::iter::Peekable;
use core::ops::Range;
use eventfull_core::ItemRef;
use eventfull_store::{ChunkCache, EventItem, EventReads, RunSnapshot, StoreError, TrackSnapshot};
use std::sync::Arc;
use ww_si::Count;
use ww_si::units::Item;

/// Every tick a track can have an item at, but the last.
pub const ALL_TIME: Range<Tick> = Tick(i64::MIN)..Tick(i64::MAX);

/// A track could not be read.
#[derive(Debug)]
pub enum ReadError {
    /// The store could not read it.
    Store(StoreError),
    /// More of its items came late than a read takes.
    TooManyLate {
        /// The most it takes.
        max: usize,
    },
}

impl core::fmt::Display for ReadError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ReadError::Store(_) => f.write_str("the store could not read the track"),
            ReadError::TooManyLate { max } => write!(f, "more than {max} items of the track came late"),
        }
    }
}

impl core::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            ReadError::Store(e) => Some(e),
            ReadError::TooManyLate { .. } => None,
        }
    }
}

impl From<StoreError> for ReadError {
    fn from(e: StoreError) -> Self {
        ReadError::Store(e)
    }
}

/// An item and its place on the track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacedItem {
    /// When it starts.
    pub start: Tick,
    /// When it ends: the start, for an instant.
    pub end: Tick,
    /// Which of the items that start then, 0 the first.
    pub nth: u64,
    /// What names it for good, once its chunk is final.
    pub lasting: Option<ItemRef>,
    /// Its flags: [END_ESTIMATED](crate::END_ESTIMATED) on a track of spans whose ends an extent gave.
    pub flags: u32,
    /// Its bytes.
    pub payload: Vec<u8>,
}

/// How far a track has grown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grown {
    /// How many items it holds.
    pub items: Count<Item, u64>,
    /// The start of its last item, and which of the items that start then it is.
    pub last: Option<(Tick, u64)>,
}

impl Grown {
    /// How far `track` of `run` has grown, read through `cache`. Nothing for a track the run does not have.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read it.
    pub fn of(run: &RunSnapshot, track: TrackId, cache: &Arc<ChunkCache>) -> Result<Self, StoreError> {
        // A late item starts before one that is final, so the last item is never one of them.
        let late = run.backfill.as_deref().and_then(|run| run.tracks.get(&track)).map_or(0, TrackSnapshot::len);
        let Some(main) = run.tracks.get(&track) else {
            return Ok(Self { items: Count::new(late), last: None });
        };
        let reads = main.reads(cache.clone())?;
        let last = reads.end_ordinal().checked_sub(1);
        let last = match last.map(|ordinal| reads.start(ordinal)).transpose()?.flatten().zip(last) {
            Some((start, ordinal)) => Some((Tick(start), ordinal.saturating_sub(reads.lower_bound(start)?))),
            None => None,
        };
        Ok(Self { items: Count::new(reads.len() + late), last })
    }
}

/// The items of one track of a run, as they were when it was opened.
pub struct TrackReader {
    main: Option<EventReads<'static>>,
    /// Items that came after a later one was final, by start.
    late: Vec<EventItem>,
    /// What names an item of the run, its ordinal left out.
    names: ItemRef,
    /// The same of the late items, and how many of those are final.
    late_names: ItemRef,
    late_final: u64,
}

impl core::fmt::Debug for TrackReader {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TrackReader").field("names", &self.names).field("len", &self.len()).finish()
    }
}

impl TrackReader {
    /// Reads `track` of `run` through `cache`, with at most `late_max` items that came late. `None` when the run has no
    /// such track.
    ///
    /// # Errors
    ///
    /// [ReadError] when the store cannot read it, or more items came late.
    pub fn open(run: &RunSnapshot, track: TrackId, cache: &Arc<ChunkCache>, late_max: usize) -> Result<Option<Self>, ReadError> {
        let main = run.tracks.get(&track);
        let backfill = run.backfill.as_deref().and_then(|run| run.tracks.get(&track).map(|track| (run, track)));
        if main.is_none() && backfill.is_none() {
            return Ok(None);
        }
        let main = main.map(|track| track.reads(cache.clone())).transpose()?;
        let names = ItemRef { run: run.run, track, ordinal: 0 };
        let mut reader = Self { main, late: Vec::new(), names, late_names: names, late_final: 0 };
        if let Some((run, track)) = backfill {
            if track.len() > late_max as u64 {
                return Err(ReadError::TooManyLate { max: late_max });
            }
            reader.late = track.items(None, cache)?.items;
            reader.late_names.run = run.run;
            reader.late_final = track.sealed_items();
        }
        Ok(Some(reader))
    }

    /// How many items it holds.
    pub fn len(&self) -> u64 {
        self.main.as_ref().map_or(0, EventReads::len) + self.late.len() as u64
    }

    /// Whether it holds no item.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many items start in `range`.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read the track.
    pub fn count(&self, range: &Range<Tick>) -> Result<Count<Item, u64>, StoreError> {
        let main = self.ordinals(range)?;
        Ok(Count::new(main.end.saturating_sub(main.start) + self.late_in(range).len() as u64))
    }

    /// The items that start in `range`, in order of start; those that came late after the others of their start.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read the track, here or at an item.
    pub fn items(&self, range: &Range<Tick>) -> Result<impl Iterator<Item = Result<PlacedItem, StoreError>> + '_, StoreError> {
        let ordinals = self.ordinals(range)?;
        let main = self.main.as_ref().map(|reads| reads.iter_items(ordinals)).into_iter().flatten();
        Ok(Merged {
            reader: self,
            main: main.peekable(),
            late: self.late_in(range).iter().peekable(),
            last: None,
        })
    }

    /// The `nth` item that starts at `start`.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read the track.
    pub fn item(&self, start: Tick, nth: u64) -> Result<Option<PlacedItem>, StoreError> {
        let Some(after) = start.0.checked_add(1) else { return Ok(None) };
        let at = start..Tick(after);
        let ordinals = self.ordinals(&at)?;
        let in_main = ordinals.end.saturating_sub(ordinals.start);
        if nth < in_main {
            let reads = self.main.as_ref();
            let item = reads.map(|reads| reads.get(ordinals.start + nth)).transpose()?.flatten();
            return Ok(item.map(|item| self.placed(item, nth)));
        }
        let late = usize::try_from(nth - in_main).ok().and_then(|at_late| self.late_in(&at).get(at_late));
        Ok(late.map(|item| self.placed_late(item, nth)))
    }

    /// The last item that starts at `at` or before it.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read the track.
    pub fn last_at(&self, at: Tick) -> Result<Option<PlacedItem>, StoreError> {
        let start = match &self.main {
            Some(reads) => match reads.last_at_or_before(at.0)? {
                Some(ordinal) => reads.start(ordinal)?,
                None => None,
            },
            None => None,
        };
        let late = self.late.get(..self.late.partition_point(|item| item.start <= at.0)).and_then(<[_]>::last);
        let Some(start) = start.max(late.map(|item| item.start)).map(Tick) else {
            return Ok(None);
        };
        let same = self.count(&(start..Tick(start.0.saturating_add(1))))?;
        self.item(start, same.get().saturating_sub(1))
    }

    /// The ordinals of the run's own items that start in `range`.
    fn ordinals(&self, range: &Range<Tick>) -> Result<Range<u64>, StoreError> {
        let Some(reads) = &self.main else { return Ok(0..0) };
        let start = reads.lower_bound(range.start.0)?;
        Ok(start..reads.lower_bound(range.end.0)?.max(start))
    }

    fn late_in(&self, range: &Range<Tick>) -> &[EventItem] {
        let start = self.late.partition_point(|item| item.start < range.start.0);
        let end = self.late.partition_point(|item| item.start < range.end.0);
        self.late.get(start..end).unwrap_or_default()
    }

    fn placed(&self, item: EventItem, nth: u64) -> PlacedItem {
        let is_final = self.main.as_ref().is_some_and(|reads| item.ordinal < reads.open_first());
        let lasting = is_final.then_some(ItemRef { ordinal: item.ordinal, ..self.names });
        PlacedItem {
            start: Tick(item.start),
            end: Tick(item.end),
            nth,
            lasting,
            flags: item.flags,
            payload: item.payload,
        }
    }

    fn placed_late(&self, item: &EventItem, nth: u64) -> PlacedItem {
        let lasting = (item.ordinal < self.late_final).then_some(ItemRef { ordinal: item.ordinal, ..self.late_names });
        PlacedItem {
            start: Tick(item.start),
            end: Tick(item.end),
            nth,
            lasting,
            flags: item.flags,
            payload: item.payload.clone(),
        }
    }
}

/// The items of a range, the late ones among the others. It begins before the first item of a start, so the count of
/// items seen at a start is an item's place.
struct Merged<'r, M: Iterator<Item = Result<EventItem, StoreError>>> {
    reader: &'r TrackReader,
    main: Peekable<M>,
    late: Peekable<core::slice::Iter<'r, EventItem>>,
    /// The start and place of the item before.
    last: Option<(i64, u64)>,
}

impl<M: Iterator<Item = Result<EventItem, StoreError>>> Merged<'_, M> {
    fn nth(&mut self, start: i64) -> u64 {
        let nth = match self.last {
            Some((last, nth)) if last == start => nth + 1,
            _ => 0,
        };
        self.last = Some((start, nth));
        nth
    }
}

impl<M: Iterator<Item = Result<EventItem, StoreError>>> Iterator for Merged<'_, M> {
    type Item = Result<PlacedItem, StoreError>;

    fn next(&mut self) -> Option<Self::Item> {
        let late_first = match (self.main.peek(), self.late.peek()) {
            (Some(Ok(main)), Some(late)) => late.start < main.start,
            (None, Some(_)) => true,
            (Some(Err(_)) | None, _) | (Some(Ok(_)), None) => false,
        };
        if late_first {
            let item = self.late.next()?;
            let nth = self.nth(item.start);
            return Some(Ok(self.reader.placed_late(item, nth)));
        }
        Some(self.main.next()?.map(|item| {
            let nth = self.nth(item.start);
            self.reader.placed(item, nth)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Capture, Captures, EventsTrack, EventsWriter, TrackHints};

    /// More late items than any test has.
    const LATE_MAX: usize = 100;

    fn run() -> (Captures, Capture, TrackId, EventsWriter) {
        let captures = Captures::in_memory(crate::SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let mut capture = captures.begin(1).expect("a run");
        let shape = EventsTrack {
            label: "text",
            dimensions: &[],
            item_crate: sw_items::ITEMS_VERSION,
            item_path: "Text",
            item_wire: sw_items::WIRE,
            spans: false,
        };
        let (track, writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
        (captures, capture, track, writer)
    }

    fn push(writer: &mut EventsWriter, items: &[(i64, &str)]) {
        for (at, text) in items {
            writer.push(Tick(*at), Tick(*at), 0, text.as_bytes()).expect("the item is written");
        }
    }

    /// The items as start, place and text.
    fn placed(items: impl Iterator<Item = Result<PlacedItem, StoreError>>) -> Vec<(i64, u64, String)> {
        let told = |item: PlacedItem| (item.start.0, item.nth, String::from_utf8(item.payload).expect("the tests write text"));
        items.map(|item| told(item.expect("the item reads"))).collect()
    }

    #[test]
    fn late_items_stand_among_the_others_and_each_is_found_by_its_place() {
        let (captures, capture, track, mut writer) = run();
        push(&mut writer, &[(10, "a"), (20, "b"), (20, "c"), (30, "d")]);
        writer.seal().expect("what was written is final");
        push(&mut writer, &[(15, "late"), (20, "late too"), (40, "open")]);
        let cache = captures.store().cache();
        let reader = TrackReader::open(&capture.snapshot(), track, cache, LATE_MAX)
            .expect("readable")
            .expect("the run has it");

        let all = placed(reader.items(&ALL_TIME).expect("readable"));
        let expected = [
            (10, 0, "a"),
            (15, 0, "late"),
            (20, 0, "b"),
            (20, 1, "c"),
            (20, 2, "late too"),
            (30, 0, "d"),
            (40, 0, "open"),
        ];
        assert_eq!(all, expected.map(|(at, nth, text)| (at, nth, text.to_owned())));
        assert_eq!(
            (reader.len(), reader.count(&(Tick(15)..Tick(30))).expect("readable").get()),
            (7, 4),
            "a range leaves out its end"
        );
        for (at, nth, text) in expected {
            let found = reader.item(Tick(at), nth).expect("readable").expect("the place holds an item");
            assert_eq!(found.payload, text.as_bytes(), "{at} {nth}");
        }
        assert_eq!(reader.item(Tick(20), 3).expect("readable"), None, "no fourth item starts then");

        let lasting = |at, nth| reader.item(Tick(at), nth).expect("readable").expect("there").lasting;
        let of_run = lasting(20, 1).expect("a final item has a lasting name");
        assert_eq!((of_run.run, of_run.track, of_run.ordinal), (capture.id(), track, 2));
        assert_eq!(lasting(40, 0), None, "an open item may still move");

        let at = |tick| reader.last_at(Tick(tick)).expect("readable").map(|item| item.payload);
        assert_eq!([at(9), at(16), at(25)], [None, Some(b"late".to_vec()), Some(b"late too".to_vec())]);
    }

    #[test]
    fn more_late_items_than_allowed_are_an_error() {
        let (captures, capture, track, mut writer) = run();
        push(&mut writer, &[(10, "a")]);
        writer.seal().expect("what was written is final");
        push(&mut writer, &[(1, "late"), (2, "late too")]);
        let refused = TrackReader::open(&capture.snapshot(), track, captures.store().cache(), 1);
        assert!(matches!(refused, Err(ReadError::TooManyLate { max: 1 })), "{refused:?}");
    }

    #[test]
    fn growth_counts_late_items_and_names_the_last_one() {
        let (captures, capture, track, mut writer) = run();
        let grown = || Grown::of(&capture.snapshot(), track, captures.store().cache()).expect("readable");
        assert_eq!(grown(), Grown::default(), "an empty track");
        push(&mut writer, &[(10, "a"), (20, "b"), (20, "c")]);
        assert_eq!(grown(), Grown { items: Count::new(3), last: Some((Tick(20), 1)) });
        writer.seal().expect("what was written is final");
        push(&mut writer, &[(5, "late")]);
        assert_eq!(grown(), Grown { items: Count::new(4), last: Some((Tick(20), 1)) });
    }
}
