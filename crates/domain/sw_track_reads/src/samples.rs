//! `capture.samples` (SCR-1): the numbers of a track as a stream of blocks.
//!
//! The track is read as it was when the stream was opened, some blocks at a time and off the thread that serves calls.
//! The next ones are read once the caller took those. A caller that stops goes on later after the last sample it has.

use super::held::Placed;
use super::{Opened, Reply, TrackHost, find, name, tick, ticks, time, unknown, unread};
use core::ops::Range;
use futures_lite::stream;
use std::collections::VecDeque;
use std::sync::Arc;
use sw_api_types::{ItemRef, LookupError, SessionTime, TrackRef};
use sw_capture::Tick;
use sw_capture::eventfull_store::StoreError;
use sw_capture_api::{BLOCK_SAMPLES_MAX, BlockTimesOwned, CaptureError, ItemPlace, SampleBlockOwned, SamplesSpec};
use sw_reader::{ItemNumber, PlacedItem, is_stated};
use sw_session_host::calls::invalid;
use sw_session_host::host::{Tasks, blocking};
use wire_weaver::call::{CallError, Error, ItemStream, item_stream};
use ww_api::prelude::MaxLen;
use ww_si::exact_units::{Ratio64, Rounding};
use ww_si::units::{Channel, Item};
use ww_si::{Count, Index, Nanos};

/// What the thread that reads samples is called.
const READING: &str = "samples";

/// Most items read at once: 64 full blocks, 1 MiB.
const ITEMS_AT_ONCE_MAX: Count<Item, u32> = Count::new(65_536);
/// Samples in a full block. As JSON with a time for each it takes at most 52 KiB, so one fits a reply of
/// [READ_REPLY_MAX](sw_capture_api::READ_REPLY_MAX), and several of an even track do.
const BLOCK_FULL: Count<Item, u32> = Count::new(1_024);
/// The nanoseconds of a second.
const NANOS_A_SECOND: Ratio64 = Ratio64::int(1_000_000_000).expect("above zero");

const _: () = assert!(BLOCK_FULL.get() as usize <= BLOCK_SAMPLES_MAX, "a full block is one the contract carries");

/// The samples `spec` asks for, those that start in its range.
pub async fn samples(session: &impl TrackHost, spec: SamplesSpec) -> Reply<ItemStream<SampleBlockOwned>> {
    let placed = find(session, spec.track)?;
    let channels = placed.found.decoder.channels();
    if channels == Count::new(0) {
        return Err(CallError::Api(CaptureError::NotMeasurable));
    }
    fits(&spec, channels)?;
    let rest = Rest {
        placed,
        track: spec.track,
        channel: Index::new(spec.channel),
        range: ticks(spec.range),
        after: None,
        before: None,
    };
    let tasks = Arc::clone(session.tasks());
    let first = blocking(&*tasks, READING, move || rest.from(spec.after)?.read()).await??;
    if spec.after.is_none() && first.is_without_numbers() {
        return Err(CallError::Api(CaptureError::NotMeasurable));
    }
    let blocks = Blocks { tasks, ready: first.blocks, rest: first.rest };
    Ok(item_stream(stream::unfold(blocks, |mut blocks| async move {
        blocks.next().await.map(|block| (block, blocks))
    })))
}

/// Refuses a `spec` that names what a track of `channels` has not.
fn fits(spec: &SamplesSpec, channels: Count<Channel, u16>) -> Reply<()> {
    if spec.channel >= channels.get() {
        return Err(invalid(0, "the track has no such channel"));
    }
    if spec.after.is_some_and(|after| after.track != spec.track) {
        return Err(invalid(0, "`after` is a sample of another track"));
    }
    Ok(())
}

/// The blocks one caller has not taken yet.
struct Blocks {
    tasks: Arc<dyn Tasks>,
    ready: VecDeque<SampleBlockOwned>,
    /// What is not read yet; `None` after the end or an error.
    rest: Option<Rest>,
}

impl Blocks {
    async fn next(&mut self) -> Option<Result<SampleBlockOwned, Error>> {
        loop {
            if let Some(block) = self.ready.pop_front() {
                return Some(Ok(block));
            }
            let rest = self.rest.take()?;
            match blocking(&*self.tasks, READING, move || rest.read()).await {
                Ok(Ok(read)) => {
                    self.ready = read.blocks;
                    self.rest = read.rest;
                }
                Ok(Err(error)) => return Some(Err(error.into_api().map_or_else(|error| error, |api| Error::internal(api.to_string())))),
                Err(error) => return Some(Err(error)),
            }
        }
    }
}

/// The samples of a track still to read.
struct Rest {
    placed: Placed,
    track: TrackRef,
    channel: Index<Channel, u16>,
    range: Range<Tick>,
    /// The start and place of the last item read.
    after: Option<(Tick, u64)>,
    /// What names that item for good.
    before: Option<ItemRef>,
}

/// What was read at once.
struct Read {
    blocks: VecDeque<SampleBlockOwned>,
    /// Whether there was an item, with a number or without.
    any: bool,
    rest: Option<Rest>,
}

impl Read {
    /// Whether all there is was read and none of it is a number: more to read may still bring one.
    fn is_without_numbers(&self) -> bool {
        self.any && self.blocks.is_empty() && self.rest.is_none()
    }
}

impl Rest {
    /// The samples after `after`, one of an earlier answer.
    fn from(mut self, after: Option<ItemPlace>) -> Reply<Self> {
        let Some(after) = after else { return Ok(self) };
        let place = (tick(after.at), after.nth.get());
        let opened = Opened::new(&self.placed)?;
        let item = opened.reader.item(place.0, place.1).map_err(|error| unread(&error))?;
        self.before = item.ok_or_else(|| unknown(LookupError::UnknownItem))?.lasting;
        self.after = Some(place);
        drop(opened);
        Ok(self)
    }

    /// Reads the next items, at most [ITEMS_AT_ONCE_MAX].
    fn read(mut self) -> Reply<Read> {
        let mut gathered = Vec::new();
        let read = self.gather(&mut gathered)?;
        Ok(Read {
            blocks: gathered.into_iter().map(Gathered::block).collect(),
            any: read > Count::new(0),
            rest: (read >= ITEMS_AT_ONCE_MAX).then_some(self),
        })
    }

    /// Adds the samples of the next items to `blocks` and answers how many items those were.
    fn gather(&mut self, blocks: &mut Vec<Gathered>) -> Reply<Count<Item, u32>> {
        let opened = Opened::new(&self.placed)?;
        let period = opened.reader.period();
        let from = self.after.map_or(self.range.start, |(at, _)| at.max(self.range.start));
        let items = opened.reader.items(&(from..self.range.end)).map_err(|error| unread(&error))?;
        // the first of them were read before when several items start with the last one
        let after = self.after;
        let new = |item: &Result<PlacedItem, StoreError>| match (item, after) {
            (Ok(item), Some(after)) => (item.start, item.nth) > after,
            _ => true,
        };
        let most = usize::try_from(ITEMS_AT_ONCE_MAX.get()).expect("65,536 fits in usize");
        let mut read = Count::new(0);
        for item in items.filter(new).take(most) {
            let item = item.map_err(|error| unread(&error))?;
            read += Count::new(1);
            let lost = lost(self.before, item.lasting);
            self.after = Some((item.start, item.nth));
            self.before = item.lasting;
            if let Some(number) = opened.decoder.decode(&item).channel(self.channel) {
                let place = ItemPlace {
                    track: self.track,
                    at: time(item.start),
                    nth: Index::new(item.nth),
                };
                Gathered::add(blocks, (place, period), number, lost);
            }
        }
        Ok(read)
    }
}

/// The samples lost between two that follow each other: an item number counts them too. A level stated has no such number.
fn lost(before: Option<ItemRef>, item: Option<ItemRef>) -> Count<Item, u64> {
    let between = before.zip(item).filter(|(before, item)| (before.run, before.track) == (item.run, item.track));
    let between = between.filter(|(before, item)| !is_stated(before.ordinal) && !is_stated(item.ordinal));
    Count::new(between.map_or(0, |(before, item)| item.ordinal.saturating_sub(before.ordinal).saturating_sub(1)))
}

/// A block being filled.
struct Gathered {
    starts: Vec<SessionTime>,
    values: Vec<f64>,
    unit: String,
    lost: Count<Item, u64>,
    /// The ticks between two samples of the track; `None` on one of events.
    period: Option<Ratio64>,
    last: ItemPlace,
}

impl Gathered {
    /// Adds the sample at `place` of a track of `period` to the last of `blocks`; to a new one after a loss or a gap,
    /// for another unit or once that one is full.
    fn add(blocks: &mut Vec<Self>, (place, period): (ItemPlace, Option<Ratio64>), sample: ItemNumber<'_>, lost: Count<Item, u64>) {
        match blocks.last_mut().filter(|last| lost == Count::new(0) && last.takes(&sample, place.at)) {
            Some(last) => {
                last.starts.push(place.at);
                last.values.push(sample.number);
                last.last = place;
            }
            None => blocks.push(Self {
                starts: vec![place.at],
                values: vec![sample.number],
                unit: sample.unit.into_owned(),
                lost,
                period,
                last: place,
            }),
        }
    }

    /// Whether `sample` at `at` goes on this block: it has room, the unit is the same and the pace holds.
    fn takes(&self, sample: &ItemNumber<'_>, at: SessionTime) -> bool {
        let held = Count::<Item, u32>::new(u32::try_from(self.values.len()).unwrap_or(u32::MAX));
        let in_pace = || match (self.period, self.starts.first()) {
            (Some(period), Some(first)) => is_in_pace(period, held, Nanos::new(at.raw().saturating_sub(first.raw()))),
            _ => true,
        };
        held < BLOCK_FULL && self.unit == sample.unit && in_pace()
    }

    fn block(self) -> SampleBlockOwned {
        SampleBlockOwned {
            times: times(self.starts, self.period),
            values: MaxLen::new(self.values).expect("at most BLOCK_FULL"),
            unit: name(&self.unit),
            lost: self.lost,
            last: Some(self.last),
        }
    }
}

/// Whether the sample `nth` after another, `apart` from it, lies where `period` puts it. Both starts are whole ticks,
/// each up to one before the exact place.
fn is_in_pace(period: Ratio64, nth: Count<Item, u32>, apart: Nanos<i64>) -> bool {
    let whole = period.apply_rounded(i64::from(nth.get()), Rounding::Floor);
    whole.is_some_and(|whole| apart.get() == whole || apart.get() == whole.saturating_add(1))
}

/// `starts` by the exact rate of a track of `period`, else by their step where it is the same to the nanosecond, else
/// each.
fn times(starts: Vec<SessionTime>, period: Option<Ratio64>) -> BlockTimesOwned {
    let paced = period.and_then(|period| {
        let step = period.apply_rounded(1, Rounding::NearestEven).and_then(|step| u64::try_from(step).ok())?;
        Some((Nanos::new(step), NANOS_A_SECOND.checked_div(period)?))
    });
    if let (Some(start), Some((step, rate))) = (starts.first(), paced) {
        return BlockTimesOwned::Even { start: *start, step, rate: Some(rate) };
    }
    let step = |pair: &[SessionTime]| match pair {
        [one, next] => next.raw().checked_sub(one.raw()).and_then(|step| u64::try_from(step).ok()).filter(|step| *step > 0),
        _ => None,
    };
    let mut steps = starts.windows(2).map(step);
    if let (Some(start), Some(Some(first))) = (starts.first(), steps.next())
        && steps.all(|step| step == Some(first))
    {
        return BlockTimesOwned::Even { start: *start, step: Nanos::new(first), rate: None };
    }
    BlockTimesOwned::Each(MaxLen::new(starts).expect("at most BLOCK_FULL"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(raw: &[i64]) -> Vec<SessionTime> {
        raw.iter().map(|at| time(Tick(*at))).collect()
    }

    #[test]
    fn times_are_even_only_to_the_nanosecond() {
        let even = BlockTimesOwned::Even { start: time(Tick(5)), step: Nanos::new(10), rate: None };
        assert_eq!(times(at(&[5, 15, 25]), None), even);
        for uneven in [&[5][..], &[5, 5], &[5, 15, 26]] {
            assert!(
                matches!(times(at(uneven), None), BlockTimesOwned::Each(each) if each.len() == uneven.len()),
                "{uneven:?}"
            );
        }
    }

    #[test]
    fn a_track_with_a_pace_tells_its_exact_rate() {
        let period = Ratio64::new(62_500, 3).expect("48 kHz in nanoseconds");
        let rate = Ratio64::int(48_000);
        // one sample too: the next block goes on in the same pace
        for starts in [&[7][..], &[7, 20_840, 41_673]] {
            let even = BlockTimesOwned::Even { start: time(Tick(7)), step: Nanos::new(20_833), rate };
            assert_eq!(times(at(starts), Some(period)), even);
        }
        let ntsc = Ratio64::new(1_001_000_000, 60).expect("60 a second, a thousandth slower");
        let told = times(at(&[0]), Some(ntsc));
        assert!(matches!(told, BlockTimesOwned::Even { rate, .. } if rate == Ratio64::new(60_000, 1001)), "{told:?}");
    }

    #[test]
    fn a_pace_holds_to_the_nanosecond_from_any_sample_on() {
        let period = Ratio64::new(62_500, 3).expect("48 kHz in nanoseconds");
        let start = |nth: i64| period.apply_rounded(nth, Rounding::Floor).expect("small");
        for first in 0..3 {
            for nth in 1..1_024_u32 {
                let apart = start(first + i64::from(nth)) - start(first);
                assert!(is_in_pace(period, Count::new(nth), Nanos::new(apart)), "sample {nth} after {first}");
                assert!(!is_in_pace(period, Count::new(nth), Nanos::new(apart + 2)), "a gap");
            }
        }
    }

    #[test]
    fn a_loss_is_what_the_item_numbers_leave_out() {
        let item = |nonce, ordinal| {
            let run = sw_capture::RunId { record: [1; 16], nonce };
            Some(ItemRef { run, track: sw_capture::TrackId(1), ordinal })
        };
        let told = [
            (None, item(1, 9)),
            (item(1, 1), item(1, 2)),
            (item(1, 1), item(1, 5)),
            (item(1, 1), item(2, 5)),
            (item(1, 1), None),
            (item(1, 1), item(1, 1 << 63)),
            (item(1, 1 << 63), item(1, 5)),
        ];
        assert_eq!(told.map(|(before, item)| lost(before, item).get()), [0, 0, 3, 0, 0, 0, 0]);
    }

    #[test]
    fn a_loss_a_gap_another_unit_and_a_full_block_begin_a_block() {
        let run = sw_capture::RunId { record: [1; 16], nonce: 1 };
        let track = TrackRef { run, track: sw_capture::TrackId(1) };
        let full = i64::from(BLOCK_FULL.get());
        let mut blocks = Vec::new();
        let mut add = |unit: &'static str, at, lost| {
            let sample = ItemNumber { number: 1.0, unit: unit.into() };
            let place = ItemPlace { track, at: time(Tick(at)), nth: Index::new(0) };
            Gathered::add(&mut blocks, (place, Some(Ratio64::ONE)), sample, Count::new(lost));
        };
        (0..=full).for_each(|at| add("V", at, 0));
        add("A", full + 1, 0);
        add("A", full + 2, 7);
        add("A", full + 9, 0);
        let told: Vec<_> = blocks.iter().map(|block| (block.values.len(), block.unit.as_str(), block.lost.get())).collect();
        let whole = usize::try_from(full).expect("small");
        assert_eq!(told, [(whole, "V", 0), (1, "V", 0), (1, "A", 0), (1, "A", 7), (1, "A", 0)]);
        assert_eq!(blocks[0].last.at, time(Tick(full - 1)), "the last sample of the block");
    }
}
