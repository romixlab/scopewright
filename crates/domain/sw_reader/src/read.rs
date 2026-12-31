//! Reading one track of a run on the session's time: its items, those still open, and the late ones its backfill run
//! holds, in order of start.

use crate::source::{ItemIter, Opened, TrackItems, TrackSource};
use core::iter::Peekable;
use core::ops::Range;
use eventfull_core::ItemRef;
use eventfull_core::TrackId;
use eventfull_store::{ChunkCache, EventItem, RunSnapshot, StoreError, TrackSnapshot};
use std::sync::Arc;
use sw_capture::{Tick, Ticks};
use ww_si::units::Item;
use ww_si::{Count, Magnitude};
use ww_tape::Ratio64;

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
    /// Its flags: [END_ESTIMATED](sw_capture::END_ESTIMATED) on a track of spans whose ends an extent gave.
    pub flags: u32,
    /// Its bytes: of a sample, its values as stored, little-endian.
    pub payload: Vec<u8>,
    /// What a stored number of a sample is worth in the unit of its track; `None` for an item that is no sample.
    pub scale: Option<Magnitude>,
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

/// An event by its number on its track, at its time on the track's own clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberedItem {
    /// Its number, as an [ItemRef] has it.
    pub ordinal: u64,
    /// When it starts.
    pub start: Tick,
    /// Its flags.
    pub flags: u32,
    /// Its bytes.
    pub payload: Vec<u8>,
}

/// The numbers of the events of a track that did not come late.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ordinals {
    /// The number of the first one held: items dropped from memory are before it.
    pub first: u64,
    /// The number after the last one that keeps its number.
    pub stable: u64,
    /// The number after the last one.
    pub end: u64,
}

/// The items of one track of a run, as they were when it was opened, at their times in the session.
pub struct TrackReader<'r> {
    track: Opened<'r>,
    /// The ticks from the track's clock to the session's.
    shift: Ticks,
}

impl core::fmt::Debug for TrackReader<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TrackReader")
            .field("names", &self.track.names)
            .field("shift", &self.shift)
            .field("len", &self.len())
            .finish()
    }
}

impl<'r> TrackReader<'r> {
    /// Reads `track` of `source`, whose clock is `shift` ticks before the session's, with at most `late_max` items
    /// that came late. `None` when the run has no such track.
    ///
    /// # Errors
    ///
    /// [ReadError] when the store cannot read it, or more items came late.
    pub fn open(source: &'r TrackSource, track: TrackId, shift: Ticks, late_max: usize) -> Result<Option<Self>, ReadError> {
        Ok(source.track(track, late_max)?.map(|track| Self { track, shift }))
    }

    /// How far it had grown when it was opened.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read it.
    pub fn grown(&self) -> Result<Grown, StoreError> {
        let last = self.last_at(ALL_TIME.end)?;
        Ok(Grown {
            items: Count::new(self.len()),
            last: last.map(|item| (item.start, item.nth)),
        })
    }

    /// The ticks from one sample to the next, exact; `None` for a track of events.
    pub fn period(&self) -> Option<Ratio64> {
        self.track.main.as_ref().and_then(TrackItems::period)
    }

    /// How many items it holds.
    pub(crate) fn len(&self) -> u64 {
        self.track.main.as_ref().map_or(0, TrackItems::len) + self.track.late.len() as u64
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
        let main: ItemIter<'_> = match &self.track.main {
            Some(main) => main.iter(ordinals),
            None => Box::new(core::iter::empty()),
        };
        Ok(Merged {
            reader: self,
            main: main.peekable(),
            late: self.late_in(range).iter().peekable(),
            last: None,
        })
    }

    /// How many of the items that start in `range` came late: they started before one that was final already.
    pub fn count_late(&self, range: &Range<Tick>) -> Count<Item, u64> {
        Count::new(self.late_in(range).len() as u64)
    }

    /// The items that start in `range` and came late, in order of start.
    pub fn late_items(&self, range: &Range<Tick>) -> impl Iterator<Item = Result<PlacedItem, StoreError>> + '_ {
        let from = self.own(range.start);
        let first = self.track.late.partition_point(|item| item.start < from);
        let late = self.late_in(range).iter().zip(first..);
        late.map(|(item, at)| self.place_of_late(item, at).map(|nth| self.placed_late(item, nth)))
    }

    /// When the last final item starts: from here on an item may still come to stand anywhere, before it only a late
    /// one. `None` while none is final, as on a state track that is written.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read the track.
    pub fn last_final(&self) -> Result<Option<Tick>, StoreError> {
        let last = self.track.main.as_ref().map(TrackItems::last_final).transpose()?.flatten();
        Ok(last.map(|start| self.session(start)))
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
            let main = self.track.main.as_ref();
            let item = main.map(|main| main.get(ordinals.start + nth)).transpose()?.flatten();
            return Ok(item.map(|item| self.placed(item, nth)));
        }
        let late = usize::try_from(nth - in_main).ok().and_then(|at_late| self.late_in(&at).get(at_late));
        Ok(late.map(|item| self.placed_late(item, nth)))
    }

    /// The item that `item` names for good; `None` when the track holds none of that name.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read the track.
    pub fn named(&self, item: ItemRef) -> Result<Option<PlacedItem>, StoreError> {
        let is_of = |names: ItemRef| names.run == item.run && names.track == item.track;
        if let Some(main) = self.track.main.as_ref().filter(|_| is_of(self.track.names)) {
            let position = main.position(item.ordinal);
            let found = position.map(|position| main.get(position)).transpose()?.flatten();
            if let Some((position, found)) = position.zip(found) {
                let nth = position.saturating_sub(main.lower_bound(found.start)?);
                return Ok(main.is_final(&found).then(|| self.placed(found, nth)));
            }
        }
        if !is_of(self.track.late_names) || item.ordinal >= self.track.late_final {
            return Ok(None);
        }
        let late = &self.track.late;
        let Some((at, found)) = late.iter().enumerate().find(|(_, late)| late.ordinal == item.ordinal) else {
            return Ok(None);
        };
        Ok(Some(self.placed_late(found, self.place_of_late(found, at)?)))
    }

    /// Which of the items of its start the late `item` is, the one at `at` of the late ones: those that did not come
    /// late are before it.
    fn place_of_late(&self, item: &EventItem, at: usize) -> Result<u64, StoreError> {
        let start = self.session(item.start);
        let same = self.ordinals(&(start..Tick(start.0.saturating_add(1))))?;
        let before = at.saturating_sub(self.track.late.partition_point(|other| other.start < item.start));
        Ok(same.end.saturating_sub(same.start).saturating_add(before as u64))
    }

    /// The last item that starts at `at` or before it.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read the track.
    pub fn last_at(&self, at: Tick) -> Result<Option<PlacedItem>, StoreError> {
        let own = self.own(at);
        let start = self.track.main.as_ref().map(|main| main.last_start(own)).transpose()?.flatten();
        let late = &self.track.late;
        let late = late.get(..late.partition_point(|item| item.start <= own)).and_then(<[_]>::last);
        let Some(start) = start.max(late.map(|item| item.start)).map(|start| self.session(start)) else {
            return Ok(None);
        };
        let same = self.count(&(start..Tick(start.0.saturating_add(1))))?;
        self.item(start, same.get().saturating_sub(1))
    }

    /// The track's own tick at `at` of the session.
    fn own(&self, at: Tick) -> i64 {
        // the ends of all time stay where they are on every clock
        if at == ALL_TIME.start || at == ALL_TIME.end {
            at.0
        } else {
            at.0.saturating_sub(self.shift.0)
        }
    }

    /// The session's tick at the track's own `at`.
    fn session(&self, at: i64) -> Tick {
        Tick(at.saturating_add(self.shift.0))
    }

    /// The positions of the items that start in `range` and did not come late.
    /// The numbers its events have; `None` for a series, whose samples are no events.
    pub fn numbers(&self) -> Option<Ordinals> {
        match &self.track.main {
            Some(TrackItems::Events { reads, ends }) => {
                let end = reads.end_ordinal();
                Some(Ordinals {
                    first: reads.first_ordinal().unwrap_or(end),
                    stable: end.min(*ends),
                    end,
                })
            }
            Some(TrackItems::Series(_)) => None,
            None => Some(Ordinals::default()),
        }
    }

    /// The events of these numbers, in their order, without those that came late.
    pub fn numbered(&self, ordinals: Range<u64>) -> impl Iterator<Item = Result<NumberedItem, StoreError>> + '_ {
        let reads = match &self.track.main {
            Some(TrackItems::Events { reads, .. }) => Some(reads.iter_items(ordinals)),
            Some(TrackItems::Series(_)) | None => None,
        };
        reads.into_iter().flatten().map(|item| {
            let EventItem { ordinal, start, flags, payload, .. } = item?;
            Ok(NumberedItem { ordinal, start: Tick(start), flags, payload })
        })
    }

    /// The numbers of the items that start in `range`, times of the session.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read the track.
    pub fn ordinals(&self, range: &Range<Tick>) -> Result<Range<u64>, StoreError> {
        let Some(main) = &self.track.main else { return Ok(0..0) };
        let start = main.lower_bound(self.own(range.start))?;
        Ok(start..main.lower_bound(self.own(range.end))?.max(start))
    }

    fn late_in(&self, range: &Range<Tick>) -> &[EventItem] {
        let (from, to) = (self.own(range.start), self.own(range.end));
        let late = &self.track.late;
        let start = late.partition_point(|item| item.start < from);
        late.get(start..late.partition_point(|item| item.start < to)).unwrap_or_default()
    }

    fn placed(&self, item: EventItem, nth: u64) -> PlacedItem {
        let main = self.track.main.as_ref();
        let lasting = main.is_some_and(|main| main.is_final(&item)).then_some(self.track.names);
        let scale = main.and_then(|main| main.scale(&item));
        self.at_its_place(item, nth, lasting, scale)
    }

    fn placed_late(&self, item: &EventItem, nth: u64) -> PlacedItem {
        let lasting = (item.ordinal < self.track.late_final).then_some(self.track.late_names);
        self.at_its_place(item.clone(), nth, lasting, None)
    }

    /// `item` at its time in the session, named by its ordinal among the items `names` names.
    fn at_its_place(&self, item: EventItem, nth: u64, names: Option<ItemRef>, scale: Option<Magnitude>) -> PlacedItem {
        PlacedItem {
            start: self.session(item.start),
            end: self.session(item.end),
            nth,
            lasting: names.map(|names| ItemRef { ordinal: item.ordinal, ..names }),
            flags: item.flags,
            payload: item.payload,
            scale,
        }
    }
}

/// The items of a range, the late ones among the others. It begins before the first item of a start, so the count of
/// items seen at a start is an item's place.
struct Merged<'s> {
    reader: &'s TrackReader<'s>,
    main: Peekable<ItemIter<'s>>,
    late: Peekable<core::slice::Iter<'s, EventItem>>,
    /// The start and place of the item before.
    last: Option<(i64, u64)>,
}

impl Merged<'_> {
    fn nth(&mut self, start: i64) -> u64 {
        let nth = match self.last {
            Some((last, nth)) if last == start => nth + 1,
            _ => 0,
        };
        self.last = Some((start, nth));
        nth
    }
}

impl Iterator for Merged<'_> {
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
    use eventfull_store::EventsWriter;
    use sw_capture::{Capture, Captures, EventsTrack, SessionClock, TrackHints};

    /// More late items than any test has.
    const LATE_MAX: usize = 100;

    fn run() -> (Captures, Capture, TrackId, EventsWriter) {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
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

    /// The run as a reader takes it.
    fn source(captures: &Captures, capture: &Capture) -> TrackSource {
        TrackSource::Written {
            run: capture.snapshot(),
            cache: Arc::clone(captures.store().cache()),
        }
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
        let source = source(&captures, &capture);
        let reader = TrackReader::open(&source, track, Ticks(0), LATE_MAX).expect("readable").expect("the run has it");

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
        for item in reader.items(&ALL_TIME).expect("readable").map(|item| item.expect("the item reads")) {
            if let Some(name) = item.lasting {
                assert_eq!(reader.named(name).expect("readable"), Some(item), "its name leads back to it");
            }
        }
        let open = ItemRef { ordinal: 4, ..of_run };
        assert_eq!(reader.named(open).expect("readable"), None, "an open item has no name yet");

        let at = |tick| reader.last_at(Tick(tick)).expect("readable").map(|item| item.payload);
        assert_eq!([at(9), at(16), at(25)], [None, Some(b"late".to_vec()), Some(b"late too".to_vec())]);
    }

    #[test]
    fn late_items_are_read_alone_and_the_last_final_one_is_known() {
        let (captures, capture, track, mut writer) = run();
        push(&mut writer, &[(10, "a"), (20, "b")]);
        let read = || {
            let source = source(&captures, &capture);
            let reader = TrackReader::open(&source, track, Ticks(100), LATE_MAX).expect("readable").expect("the run has it");
            let range = Tick(105)..Tick(121);
            let late = placed(reader.late_items(&range));
            assert_eq!(reader.count_late(&range).get(), late.len() as u64);
            (reader.last_final().expect("readable"), late)
        };
        assert_eq!(read(), (None, Vec::new()), "each may still move");
        writer.seal().expect("what was written is final");
        push(&mut writer, &[(1, "before"), (15, "late"), (20, "late too"), (40, "open")]);
        let late = vec![(115, 0, "late".to_owned())];
        assert_eq!(read(), (Some(Tick(120)), late), "one at the start of the last final one is not late");
    }

    #[test]
    fn a_closed_run_reads_as_it_did_while_written_and_at_its_shift() {
        let (captures, capture, track, mut writer) = run();
        push(&mut writer, &[(10, "a"), (20, "b"), (20, "c")]);
        writer.seal().expect("what was written is final");
        push(&mut writer, &[(15, "late"), (40, "open")]);
        let read = |source: &TrackSource, shift| {
            let reader = TrackReader::open(source, track, Ticks(shift), LATE_MAX).expect("readable").expect("the run has it");
            let last = reader.last_at(Tick(39 + shift)).expect("readable").map(|item| (item.start.0, item.payload));
            (placed(reader.items(&ALL_TIME).expect("readable")), last)
        };
        let (written, last) = read(&source(&captures, &capture), 0);
        assert_eq!((written.len(), last), (5, Some((20, b"c".to_vec()))));

        let id = capture.id();
        drop(writer);
        capture.close().expect("the run closed");
        let stored = TrackSource::Stored {
            run: id,
            held: Box::new(captures.store().read_relations(id).expect("the run reads")),
        };
        assert_eq!(read(&stored, 0).0, written);
        let reader = TrackReader::open(&stored, track, Ticks(5), LATE_MAX).expect("readable").expect("the run has it");
        for item in reader.items(&ALL_TIME).expect("readable").map(|item| item.expect("the item reads")) {
            let name = item.lasting.expect("every item of a closed run is final");
            assert_eq!(reader.named(name).expect("readable"), Some(item), "its name leads back to it");
        }
        let (shifted, last) = read(&stored, 1_000);
        assert_eq!(shifted, written.iter().map(|(at, nth, text)| (at + 1_000, *nth, text.clone())).collect::<Vec<_>>());
        assert_eq!(last, Some((1_020, b"c".to_vec())));
    }

    #[test]
    fn more_late_items_than_allowed_are_an_error() {
        let (captures, capture, track, mut writer) = run();
        push(&mut writer, &[(10, "a")]);
        writer.seal().expect("what was written is final");
        push(&mut writer, &[(1, "late"), (2, "late too")]);
        let refused = source(&captures, &capture);
        let refused = TrackReader::open(&refused, track, Ticks(0), 1);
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
