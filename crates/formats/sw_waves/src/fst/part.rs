//! A block of changes: what of it is needed, unpacked, and handed over in the order of the times.

use super::file::{Failure, File, Store, Stretch};
use super::head::{Block, FstError};
use super::places::{Places, Span};
use super::unpack::Pack;
use super::waves::{Lane, Wanted, at_start};
use super::{LENGTH, TWO_LENGTHS};
use crate::bytes::{Cursor, Fault};
use crate::counts::Counts;
use crate::keep::Value;
use crate::signals::count;
use core::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// Most bytes of the changes of a block that are held, unpacked.
const WAVES_MAX: Bytes<u64> = Bytes::new(256 << 20);
/// Most bytes of the values at the start of a block.
const START_MAX: Bytes<u64> = Bytes::new(128 << 20);
/// Most bytes of the times of a block, and of the table of its places.
const TABLE_MAX: Bytes<u64> = Bytes::new(64 << 20);
/// Bytes between two signals that are read with them, as that costs less than to ask twice.
const GAP_MAX: Bytes<u64> = Bytes::new(64 << 10);
/// Bytes of changes that are asked for at once, where more than one signal is in them.
const PIECE: Bytes<u64> = Bytes::new(1 << 20);
/// Bytes that hold the first numbers of a block: three of eight bytes and three of up to ten.
const BEGIN: Bytes<u64> = Bytes::new(54);
/// Bytes that hold the number of signals and how the changes are packed.
const MIDDLE: Bytes<u64> = Bytes::new(11);
/// The bytes at the end of a block that say how long its times are.
const TAIL: Bytes<u64> = Bytes::new(24);
/// A byte of packed bytes never stands for more than this many.
const RATIO_MAX: u64 = 1032;
/// What is damaged where a block does not read.
const WHAT: &str = "changes";

/// What is taken of each block.
#[derive(Debug)]
pub(super) struct Taken {
    /// In the order of their places.
    pub(super) wanted: Vec<Wanted>,
    /// The widths of all signals.
    pub(super) widths: Vec<u32>,
    /// Whether real numbers have their highest byte first.
    pub(super) is_big: bool,
}

/// Where the parts of a block are.
#[derive(Debug)]
struct Layout {
    start: u64,
    /// The values at its start, and how many signals have one.
    first: Stretch,
    signals: u64,
    /// How the changes are packed, and where: the byte before the first of them, and the end of the last.
    pack: Pack,
    waves: Span,
    /// The table of their places.
    places: Span,
    /// Its times, and how many there are.
    times: Stretch,
    steps: Count<Item, u64>,
}

/// The times of a block: each as how much later it is than the one before.
#[derive(Debug)]
struct Times {
    bytes: Vec<u8>,
    at: usize,
    /// How many there are, and how many are read.
    count: Count<Item, u64>,
    read: Count<Item, u64>,
    now: u64,
}

impl Times {
    /// Before the first of as many times as `count` says, which `bytes` hold.
    fn new(bytes: Vec<u8>, count: Count<Item, u64>) -> Self {
        Self { bytes, at: 0, count, read: Count::new(0), now: 0 }
    }

    /// Goes to the time at `place`; to the last one where that is behind the end.
    fn go(&mut self, place: u64) -> Result<u64, Fault> {
        let mut cursor = Cursor::new(self.bytes.get(self.at..).unwrap_or_default());
        while self.read.get() <= place && self.read < self.count {
            self.now = self.now.checked_add(cursor.varint()?).ok_or(Fault::Damaged)?;
            count(&mut self.read);
        }
        // it reads what is in memory
        self.at = self.at.saturating_add(usize::try_from(cursor.at().get()).unwrap_or(usize::MAX));
        Ok(self.now)
    }
}

/// A block that is unpacked as far as it is needed.
#[derive(Debug)]
pub(super) struct Part {
    /// The time of its start.
    pub(super) start: u64,
    /// The values that the signals have there; none where they go on from the block before.
    pub(super) first: Vec<(usize, Value)>,
    times: Times,
    held: Held,
    /// The lanes by the place of the time of their next change.
    queue: BinaryHeap<Reverse<(u64, usize)>>,
}

/// A time, and the place of a signal with the value that it has from then on.
pub(super) type Change = (u64, Option<(usize, Value)>);

impl Part {
    /// Reads what is `taken` of the `block`. The values at its start are read where they are `needed`, as nothing came before.
    ///
    /// # Errors
    ///
    /// The bytes do not come, or the block is damaged, or too large. A damaged signal is counted in `counts` and left out.
    pub(super) async fn load<F: File>(
        (file, store): (&mut F, &Store),
        block: Block,
        (taken, needed): (&Taken, bool),
        counts: &mut Counts,
    ) -> Result<Self, Failure<F::Error>> {
        let layout = layout(&mut *file, store, block).await?;
        let bytes = store.unpack(&mut *file, layout.times).await?;
        let times = Times::new(bytes, layout.steps);
        let (from, end) = layout.places;
        let table = store.bytes(&mut *file, from, end - from).await?;
        let is_wanted = |place: u32| taken.wanted.binary_search_by_key(&place, |wanted| wanted.place).is_ok();
        let places = Places::read((block.kind, &table), layout.waves.1 - layout.waves.0, is_wanted);
        let places = places.ok().ok_or(FstError::Damaged(WHAT))?;
        let held = held((&mut *file, store), &layout, (&places, taken), counts).await?;
        let mut part = Self {
            start: layout.start,
            first: Vec::new(),
            times,
            held,
            queue: BinaryHeap::new(),
        };
        (0..part.held.lanes.len()).for_each(|lane| part.queue(lane, counts));
        if needed {
            let all = store.unpack(file, layout.first).await?;
            part.begin(at_start(&all, (&taken.widths, layout.signals), &taken.wanted, taken.is_big))?;
        }
        Ok(part)
    }

    /// Takes the `values` at the start of the block, but for signals that change right there: they never had the one before.
    fn begin(&mut self, values: Vec<(u32, usize, Value)>) -> Result<(), FstError> {
        let first = self.times.go(0).ok().ok_or(FstError::Damaged(WHAT))?;
        let at_once = self.queue.iter().filter(|Reverse((time, _))| *time == 0 && first <= self.start);
        let lanes = at_once.filter_map(|Reverse((_, lane))| self.held.lanes.get(*lane));
        let changed: BTreeSet<u32> = lanes.map(|lane| lane.wanted.place).collect();
        let values = values.into_iter().filter(|(place, ..)| !changed.contains(place));
        self.first = values.map(|(_, signal, value)| (signal, value)).collect();
        Ok(())
    }

    /// Puts the lane at the place `lane` in the queue by its next change.
    fn queue(&mut self, lane: usize, counts: &mut Counts) {
        let Some((now, wave)) = self.held.lane(lane) else { return };
        match now.next(wave) {
            Ok(Some(time)) if time < self.times.count.get() => self.queue.push(Reverse((time, lane))),
            Ok(None) => {}
            Ok(Some(_)) | Err(_) => count(&mut counts.damaged),
        }
    }

    /// The next change; `None` behind the last one.
    pub(super) fn next(&mut self, is_big: bool, counts: &mut Counts) -> Option<Change> {
        let Reverse((place, lane)) = self.queue.pop()?;
        let Ok(time) = self.times.go(place) else {
            // without its time no further change can be placed
            count(&mut counts.damaged);
            self.queue.clear();
            return None;
        };
        let (now, wave) = self.held.lane(lane)?;
        let signal = now.wanted.signal;
        let Ok(value) = now.value(wave, is_big, counts) else {
            count(&mut counts.damaged);
            return Some((time, None));
        };
        self.queue(lane, counts);
        Some((time, value.map(|value| (signal, value))))
    }

    /// The last time of the block.
    pub(super) fn end(&mut self) -> u64 {
        self.times.go(u64::MAX).unwrap_or(self.times.now)
    }
}

/// The changes of the signals that are taken in, unpacked.
#[derive(Debug, Default)]
struct Held {
    waves: Vec<Vec<u8>>,
    lanes: Vec<Lane>,
    bytes: Bytes<u64>,
    /// Where the last of the waves stands in the block: several signals may have the same.
    last: Option<Span>,
}

impl Held {
    /// The lane at `place` and its changes.
    fn lane(&mut self, place: usize) -> Option<(&mut Lane, &[u8])> {
        let lane = self.lanes.get_mut(place)?;
        let wave = self.waves.get(lane.wave)?;
        Some((lane, wave))
    }

    /// Adds the changes of the `wanted` signal, `packed` in the block at `span`.
    fn add(&mut self, packed: &[u8], (span, wanted): (Span, Wanted), pack: Pack) -> Result<(), FstError> {
        if self.last != Some(span) {
            let mut cursor = Cursor::new(packed);
            let length = cursor.varint().ok().ok_or(FstError::Damaged(WHAT))?;
            let packed = cursor.rest();
            let bytes = if length == 0 { packed.len() as u64 } else { length };
            if bytes > (packed.len() as u64).saturating_mul(RATIO_MAX) {
                return Err(FstError::Damaged(WHAT));
            }
            let held = self.bytes.get().saturating_add(bytes);
            if held > WAVES_MAX.get() {
                return Err(FstError::Crowded(WAVES_MAX));
            }
            let wave = match usize::try_from(length) {
                Ok(0) => Some(packed.to_vec()),
                Ok(length) => pack.unpack(packed, length),
                Err(_) => None,
            };
            self.waves.push(wave.ok_or(FstError::Damaged(WHAT))?);
            (self.bytes, self.last) = (Bytes::new(held), Some(span));
        }
        self.lanes.push(Lane::new(wanted, self.waves.len().saturating_sub(1)));
        Ok(())
    }
}

/// Unpacks the changes of the signals that are `taken`, which stand at `places`.
async fn held<F: File>(
    (file, store): (&mut F, &Store),
    layout: &Layout,
    (places, taken): (&Places, &Taken),
    counts: &mut Counts,
) -> Result<Held, Failure<F::Error>> {
    let mut spans = Vec::new();
    for wanted in &taken.wanted {
        match places.of(wanted.place) {
            Some(Ok(span)) => spans.push((span, *wanted)),
            Some(Err(_)) => count(&mut counts.damaged),
            None => {}
        }
    }
    spans.sort_by_key(|(span, wanted)| (*span, wanted.place));
    let mut held = Held::default();
    let mut left = &spans[..];
    while let Some(((begin, _), _)) = left.first().copied() {
        let (together, end) = together(left);
        let (now, rest) = left.split_at(together);
        left = rest;
        if end - begin > WAVES_MAX.get() {
            return Err(FstError::Crowded(WAVES_MAX).into());
        }
        let bytes = store.bytes(&mut *file, layout.waves.0 + begin, end - begin).await?;
        for (span, wanted) in now {
            let range = usize::try_from(span.0 - begin).ok().zip(usize::try_from(span.1 - begin).ok());
            let packed = range.and_then(|(from, end)| bytes.get(from..end)).unwrap_or_default();
            match held.add(packed, (*span, *wanted), layout.pack) {
                Err(FstError::Damaged(_)) => count(&mut counts.damaged),
                added => added?,
            }
        }
    }
    Ok(held)
}

/// How many of the `spans`, which are in order, are read at once, and where the last of them ends.
fn together(spans: &[(Span, Wanted)]) -> (usize, u64) {
    let Some(((begin, mut end), _)) = spans.first().copied() else {
        return (0, 0);
    };
    let others = spans.iter().skip(1).take_while(|((from, to), _)| {
        let is_near = *from <= end.saturating_add(GAP_MAX.get()) && *to - begin <= PIECE.get() || *to <= end;
        if is_near {
            end = end.max(*to);
        }
        is_near
    });
    (1 + others.count(), end)
}

/// What was read of a block; the block is damaged where it does not read.
fn whole<T>(read: Result<T, Fault>) -> Result<T, FstError> {
    read.ok().ok_or(FstError::Damaged(WHAT))
}

/// Reads where the parts of the `block` are. Those behind the changes are found from its end.
async fn layout<F: File>(file: &mut F, store: &Store, block: Block) -> Result<Layout, Failure<F::Error>> {
    let (start, signals, first) = beginning(&mut *file, store, block).await?;
    let (pack, waves) = packed(&mut *file, store, (first, block.end)).await?;
    let (times, steps) = times(&mut *file, store, (waves, block.end)).await?;
    let places = places(file, store, (waves, times.at)).await?;
    Ok(Layout {
        start,
        first,
        signals,
        pack,
        waves: (waves, places.0),
        places,
        times,
        steps,
    })
}

/// The time at which the `block` begins, for how many signals it has the values there, and where those are.
async fn beginning<F: File>(file: &mut F, store: &Store, block: Block) -> Result<(u64, u64, Stretch), Failure<F::Error>> {
    let bytes = store.bytes(file, block.at, BEGIN.get().min(block.end - block.at)).await?;
    let mut cursor = Cursor::new(&bytes);
    let [start, unpacked, length, signals] = whole(first_numbers(&mut cursor))?;
    let first = Stretch {
        at: block.at + cursor.at().get(),
        length,
        unpacked,
        what: "first values",
        bytes_max: START_MAX,
    };
    Ok((start, signals, first))
}

/// The first numbers of a block: its time, the length of its first values, unpacked and as they are, and how many signals have
/// one.
fn first_numbers(cursor: &mut Cursor<'_>) -> Result<[u64; 4], Fault> {
    let start = cursor.long()?;
    // its last time, which its times say too, and the memory that the writer took
    cursor.take(TWO_LENGTHS)?;
    Ok([start, cursor.varint()?, cursor.varint()?, cursor.varint()?])
}

/// How the changes are packed that stand behind the `first` values of a block that ends at `end`, and the place of the byte that
/// says so, which the places of the changes count from.
async fn packed<F: File>(file: &mut F, store: &Store, (first, end): (Stretch, u64)) -> Result<(Pack, u64), Failure<F::Error>> {
    let at = first.at.checked_add(first.length).filter(|at| *at < end);
    let at = at.ok_or(FstError::Damaged(WHAT))?;
    let bytes = store.bytes(file, at, MIDDLE.get().min(end - at)).await?;
    let mut cursor = Cursor::new(&bytes);
    // how many signals the table of the places has, which that shows itself
    whole(cursor.varint())?;
    let waves = at + cursor.at().get();
    Ok((Pack::of(whole(cursor.byte())?), waves))
}

/// Where the times of a block are that ends at `end`, and how many there are. They stand behind the byte at `waves`.
async fn times<F: File>(file: &mut F, store: &Store, (waves, end): (u64, u64)) -> Result<(Stretch, Count<Item, u64>), Failure<F::Error>> {
    let damaged = FstError::Damaged(WHAT);
    let tail = end.checked_sub(TAIL.get()).filter(|tail| *tail >= waves).ok_or(damaged.clone())?;
    let bytes = store.bytes(file, tail, TAIL.get()).await?;
    let [unpacked, length, steps] = whole(last_numbers(&bytes))?;
    let times = Stretch {
        at: tail.checked_sub(length).ok_or(damaged)?,
        length,
        unpacked,
        what: "bytes of times",
        bytes_max: TABLE_MAX,
    };
    Ok((times, Count::new(steps)))
}

/// The last numbers of a block: the length of its times, unpacked and as they are, and how many there are.
fn last_numbers(bytes: &[u8]) -> Result<[u64; 3], Fault> {
    let mut cursor = Cursor::new(bytes);
    Ok([cursor.long()?, cursor.long()?, cursor.long()?])
}

/// Where the table of the places is, which stands between the byte at `waves` and the times at `times`, its length behind it.
async fn places<F: File>(file: &mut F, store: &Store, (waves, times): (u64, u64)) -> Result<Span, Failure<F::Error>> {
    let damaged = FstError::Damaged(WHAT);
    let end = times.checked_sub(LENGTH.get()).filter(|end| *end >= waves).ok_or(damaged.clone())?;
    let length = whole(Cursor::new(&store.bytes(file, end, LENGTH.get()).await?).long())?;
    let places = end.checked_sub(length).filter(|places| *places >= waves).ok_or(damaged)?;
    if length > TABLE_MAX.get() {
        return Err(FstError::TooMany("bytes of places of changes", TABLE_MAX.get()).into());
    }
    Ok((places, end))
}

#[cfg(test)]
mod tests {
    use super::{Count, Times, Wanted, together};
    use crate::signals::Kind;

    #[test]
    fn near_signals_are_read_at_once_and_far_ones_by_themselves() {
        let wanted = Wanted { place: 0, signal: 0, kind: Kind::Event, width: 1 };
        let (gap, piece) = (super::GAP_MAX.get(), super::PIECE.get());
        let of = |spans: &[(u64, u64)]| together(&spans.iter().map(|span| (*span, wanted)).collect::<Vec<_>>());
        assert_eq!(of(&[(1, 5), (1, 5), (9, 12), (12 + gap + 1, 12 + gap + 2)]), (3, 12));
        assert_eq!(of(&[(1, 5), (5, piece + 2)]), (1, 5), "more than a piece");
        // one that is larger by itself goes with those that have the same changes
        assert_eq!(of(&[(1, 3 * piece), (1, 3 * piece), (3 * piece, 3 * piece + 9)]), (2, 3 * piece));
        assert_eq!(of(&[]), (0, 0));
    }

    #[test]
    fn times_add_up_to_the_last_one() {
        let mut times = Times::new(vec![5, 0, 0x80, 1, 2], Count::new(4));
        assert_eq!([times.go(0), times.go(0), times.go(2), times.go(u64::MAX)], [Ok(5), Ok(5), Ok(133), Ok(135)]);
        let mut cut = Times::new(vec![5], Count::new(2));
        assert!(cut.go(0).is_ok() && cut.go(1).is_err());
    }
}
