//! `capture.samples` (SCR-1): the numbers of a track as a stream of blocks.
//!
//! The track is read as it was when the stream was opened, some blocks at a time and off the thread that serves calls.
//! The next ones are read once the caller took those.

use super::held::Placed;
use super::{Opened, Reply, find, name, ticks, time, unread};
use crate::state::Session;
use core::ops::Range;
use futures_lite::stream;
use std::collections::VecDeque;
use std::sync::Arc;
use sw_api_types::ItemRef;
use sw_api_types::SessionTime;
use sw_capture::Tick;
use sw_capture::eventfull_store::StoreError;
use sw_capture_api::{BLOCK_SAMPLES_MAX, BlockTimesOwned, CaptureError, SampleBlockOwned, SamplesSpec};
use sw_reader::{ItemNumber, PlacedItem};
use sw_session_host::calls::invalid;
use sw_session_host::host::{Tasks, blocking};
use wire_weaver::call::{CallError, Error, ItemStream, item_stream};
use ww_api::prelude::MaxLen;
use ww_si::units::{Channel, Item};
use ww_si::{Count, Index, Nanos};

/// What the thread that reads samples is called.
const READING: &str = "samples";

/// Most items read at once: 32 full blocks, 1 MiB.
const ITEMS_AT_ONCE_MAX: Count<Item, u32> = Count::new(65_536);

/// The samples `spec` asks for, those that start in its range.
pub(crate) async fn samples(session: &Session, spec: SamplesSpec) -> Reply<ItemStream<SampleBlockOwned>> {
    let placed = find(session, spec.track)?;
    let channels = placed.found.decoder.channels();
    if channels == Count::new(0) {
        return Err(CallError::Api(CaptureError::NotMeasurable));
    }
    if spec.channel >= channels.get() {
        return Err(invalid(0, "the track has no such channel"));
    }
    let rest = Rest {
        placed,
        channel: Index::new(spec.channel),
        range: ticks(spec.range),
        after: None,
        before: None,
    };
    let tasks = Arc::clone(&session.tasks);
    let first = blocking(&*tasks, READING, move || rest.read()).await??;
    // numbers may still come where there is more to read
    if first.blocks.is_empty() && first.any && first.rest.is_none() {
        return Err(CallError::Api(CaptureError::NotMeasurable));
    }
    let blocks = Blocks { tasks, ready: first.blocks, rest: first.rest };
    Ok(item_stream(stream::unfold(blocks, |mut blocks| async move {
        blocks.next().await.map(|block| (block, blocks))
    })))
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

impl Rest {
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
                Gathered::add(blocks, time(item.start), number, lost);
            }
        }
        Ok(read)
    }
}

/// The samples lost between two that follow each other: an item number counts them too.
fn lost(before: Option<ItemRef>, item: Option<ItemRef>) -> Count<Item, u64> {
    let between = before.zip(item).filter(|(before, item)| (before.run, before.track) == (item.run, item.track));
    Count::new(between.map_or(0, |(before, item)| item.ordinal.saturating_sub(before.ordinal).saturating_sub(1)))
}

/// A block being filled.
struct Gathered {
    starts: Vec<SessionTime>,
    values: Vec<f64>,
    unit: String,
    lost: Count<Item, u64>,
}

impl Gathered {
    /// Adds a sample to the last of `blocks`; to a new one after a loss, for another unit or once that one is full.
    fn add(blocks: &mut Vec<Self>, at: SessionTime, sample: ItemNumber<'_>, lost: Count<Item, u64>) {
        let joins = |last: &Self| lost == Count::new(0) && last.unit == sample.unit && last.values.len() < BLOCK_SAMPLES_MAX;
        match blocks.last_mut().filter(|last| joins(last)) {
            Some(last) => {
                last.starts.push(at);
                last.values.push(sample.number);
            }
            None => blocks.push(Self {
                starts: vec![at],
                values: vec![sample.number],
                unit: sample.unit.into_owned(),
                lost,
            }),
        }
    }

    fn block(self) -> SampleBlockOwned {
        SampleBlockOwned {
            times: times(self.starts),
            values: MaxLen::new(self.values).expect("at most BLOCK_SAMPLES_MAX"),
            unit: name(&self.unit),
            lost: self.lost,
        }
    }
}

/// `starts` by their step where it is the same to the nanosecond, else each.
fn times(starts: Vec<SessionTime>) -> BlockTimesOwned {
    let step = |pair: &[SessionTime]| match pair {
        [one, next] => next.raw().checked_sub(one.raw()).and_then(|step| u64::try_from(step).ok()).filter(|step| *step > 0),
        _ => None,
    };
    let mut steps = starts.windows(2).map(step);
    if let (Some(start), Some(Some(first))) = (starts.first(), steps.next())
        && steps.all(|step| step == Some(first))
    {
        return BlockTimesOwned::Even { start: *start, step: Nanos::new(first) };
    }
    BlockTimesOwned::Each(MaxLen::new(starts).expect("at most BLOCK_SAMPLES_MAX"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(raw: &[i64]) -> Vec<SessionTime> {
        raw.iter().map(|at| time(Tick(*at))).collect()
    }

    #[test]
    fn times_are_even_only_to_the_nanosecond() {
        assert_eq!(times(at(&[5, 15, 25])), BlockTimesOwned::Even { start: time(Tick(5)), step: Nanos::new(10) });
        for uneven in [&[5][..], &[5, 5], &[5, 15, 26]] {
            assert!(matches!(times(at(uneven)), BlockTimesOwned::Each(each) if each.len() == uneven.len()), "{uneven:?}");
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
        ];
        assert_eq!(told.map(|(before, item)| lost(before, item).get()), [0, 0, 3, 0, 0]);
    }

    #[test]
    fn a_loss_another_unit_and_a_full_block_begin_a_block() {
        let mut blocks = Vec::new();
        let mut add = |unit: &'static str, lost| {
            let sample = ItemNumber { number: 1.0, unit: unit.into() };
            Gathered::add(&mut blocks, time(Tick(0)), sample, Count::new(lost));
        };
        (0..=BLOCK_SAMPLES_MAX).for_each(|_| add("V", 0));
        add("A", 0);
        add("A", 7);
        let told: Vec<_> = blocks.iter().map(|block| (block.values.len(), block.unit.as_str(), block.lost.get())).collect();
        assert_eq!(told, [(BLOCK_SAMPLES_MAX, "V", 0), (1, "V", 0), (1, "A", 0), (1, "A", 7)]);
    }
}
