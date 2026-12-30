//! The samples of a series as the store holds them (FILE-25): a format whose files are as large as the recording takes them
//! block by block, with no column made of them.
//!
//! The layout says which samples of which run follow each other; the format places their frames by the same grid.

use super::{Layout, Run, layout_of};
use crate::opened::BlockSources;
use crate::{OpenError, Origin};
use core::ops::Range;
use eventfull_export_host::api::{LossOwned, Parts, Place, RecordedInput, RecordedOwned, ShapeOwned, TrackOwned};
use eventfull_export_host::{BlockSource, Blocks, Recording, SourceError};
use eventfull_export_module::{Items, items, losses::scaled_to_double};
use eventfull_feed_store::{FeedNumbers, SinkError, StoreReader, StoreSource, StoreTrack};
use eventfull_store::{Pressure, Store, StoreError};
use std::sync::Arc;
use sw_api_types::TrackId;
use sw_capture::Captures;
use sw_exports_api::SeriesExportOwned;
use sw_reader::SamplesError;
use ww_tape::samples::Scalar;
use ww_tape::{ItemNum, TrackNum};

/// Why a series of booleans does not go out as the store holds it.
const BITS: &str = "Its samples are booleans, and this format writes numbers. CSV and NumPy take them.";
/// Why runs of different numbers of channels do not.
const UNEVEN: &str = "Its runs have different numbers of channels: take a span of one.";
/// An input that nothing is read of: what a format is asked about a track without its data.
const UNREAD: RecordedInput = RecordedInput { first_item: 0, end_item: 1, shift: 0 };

/// The samples `asked` names in `captures`, as the store holds them.
pub(super) fn open(captures: &Captures, asked: &SeriesExportOwned, origin: &Origin) -> Result<BlockSources, OpenError> {
    let layout = layout_of(captures, asked)?;
    let track = asked.track.track;
    let held = match inputs(captures, &layout, track) {
        // of a run still recorded the store gives out what is sealed alone
        Err(OpenError::Samples(SamplesError::NotHeld(_))) => {
            captures.store().cut().map_err(OpenError::Store)?;
            inputs(captures, &layout, track)?
        }
        held => held?,
    };
    let (inputs, tracks) = held.into_iter().unzip();
    Ok(vec![Box::new(SeriesBlocks {
        track: layout.blocks_of(captures, origin, inputs),
        losses: layout.block_losses(),
        store: Arc::clone(captures.store()),
        tracks,
    })])
}

/// The parts of runs that `layout` reads of `track`, one after the other in time, each with where the store has it. Pieces
/// whose samples follow each other in the run are one part: the grid of the samples says where a gap lies.
fn inputs(captures: &Captures, layout: &Layout, track: TrackId) -> Result<Vec<(RecordedInput, StoreTrack)>, OpenError> {
    let read = |run: &Run| FeedNumbers::read(captures.store(), run.id, track).map_err(unread);
    let numbers = layout.runs.iter().map(read).collect::<Result<Vec<_>, _>>()?;
    let mut inputs: Vec<(RecordedInput, StoreTrack)> = Vec::new();
    // the run of the last part, and its sample after that part
    let mut next = None;
    for piece in layout.pieces.iter().filter(|piece| piece.samples.len > 0) {
        let (run, numbers) = layout.runs.get(piece.run).zip(numbers.get(piece.run)).ok_or(OpenError::NotSeries)?;
        let samples = piece.samples.samples();
        let items = in_feed(numbers, &samples)?;
        match inputs.last_mut().filter(|_| next == Some((piece.run, samples.start))) {
            Some((input, _)) => input.end_item = items.end,
            None => inputs.push((
                RecordedInput { first_item: items.start, end_item: items.end, shift: run.shift.0 },
                StoreTrack {
                    number: TrackNum::new(1),
                    run: run.id,
                    id: track,
                    first_item: ItemNum::new(items.start),
                },
            )),
        }
        next = Some((piece.run, samples.end));
    }
    Ok(inputs)
}

/// The numbers of `samples` of a run in the feed that brought them, by which the store gives them out again. A run that came
/// through no feed has its own.
fn in_feed(numbers: &FeedNumbers, samples: &Range<u64>) -> Result<Range<u64>, OpenError> {
    let named = |sample: u64| numbers.feed_item(ItemNum::new(sample)).map(ItemNum::get);
    let last = samples.end.checked_sub(1).and_then(named).and_then(|last| last.checked_add(1));
    named(samples.start)
        .zip(last)
        .map(|(first, end)| first..end)
        .ok_or_else(|| OpenError::Samples(SamplesError::NotHeld(samples.clone())))
}

/// What is told of a run whose numbers in its feed did not read.
fn unread(error: SinkError) -> OpenError {
    OpenError::Store(match error {
        SinkError::Store(error) => error,
        error => StoreError::Read(Box::new(error)),
    })
}

impl Layout {
    /// Why its samples do not go out as the store holds them; `None`: they can.
    pub(super) fn blocks_off(&self) -> Option<&'static str> {
        if self.runs.iter().any(|run| run.samples.scalar() == Scalar::Bool) {
            return Some(BITS);
        }
        let mut held = self.runs.iter().map(|run| run.samples.channels());
        let first = held.next();
        held.any(|channels| Some(channels) != first).then_some(UNEVEN)
    }

    /// The track of its blocks without their data, or why there are none.
    pub(super) fn blocks_head(&self, captures: &Captures, origin: &Origin) -> Result<TrackOwned, &'static str> {
        self.blocks_off().map_or_else(|| Ok(self.blocks_of(captures, origin, vec![UNREAD])), Err)
    }

    /// Its track, which comes from `origin`, as the blocks of `inputs`. A complex channel is one, not a column of I and one
    /// of Q.
    fn blocks_of(&self, captures: &Captures, origin: &Origin, inputs: Vec<RecordedInput>) -> TrackOwned {
        let held = self.runs.first().map_or(0, |run| run.samples.channels());
        let number = |channel: usize| u16::try_from(channel).unwrap_or(u16::MAX);
        let shape = ShapeOwned::SampleBlocks {
            channels: self.channels.iter().filter_map(|channel| self.column(*channel, "")).collect(),
            stored: self.scaling.stored,
            rate: self.rate,
            first: self.first,
            frames: Some(self.frames.get()),
            missing: Some(self.missing()),
            recorded: RecordedOwned {
                parts: if self.parts() == 2 { Parts::Iq } else { Parts::Real },
                held: number(held),
                picked: self.channels.iter().map(|channel| number(*channel)).collect(),
                is_scaled: self.scaling.rounded,
                inputs,
            },
        };
        TrackOwned { shape, ..self.track_of(captures, origin) }
    }

    /// What its blocks do not keep exactly.
    fn block_losses(&self) -> Vec<LossOwned> {
        let channels = (0..).zip(&self.channels).filter(|_| self.scaling.rounded);
        channels.map(|(part, _)| scaled_to_double(Place::Part { track: 0, part })).collect()
    }
}

/// A span of a series, given as the blocks the store holds.
struct SeriesBlocks {
    track: TrackOwned,
    losses: Vec<LossOwned>,
    store: Arc<Store>,
    /// Where each input of the track begins in the store.
    tracks: Vec<StoreTrack>,
}

impl SeriesBlocks {
    /// Where input `input` begins.
    fn begin(&self, input: usize) -> Result<StoreTrack, SourceError> {
        Ok(*self.tracks.get(input).ok_or("the recording has no such part")?)
    }
}

impl BlockSource for SeriesBlocks {
    fn track(&self) -> &TrackOwned {
        &self.track
    }

    fn losses(&self) -> Vec<LossOwned> {
        self.losses.clone()
    }

    fn blocks(&mut self, input: usize) -> Result<Recording, SourceError> {
        let track = self.begin(input)?;
        let mut source = StoreSource::new(Arc::clone(&self.store), vec![track], Pressure::Everything);
        let input = source.inputs()?.pop().ok_or("the store names no part of the recording")?;
        Ok(Recording { input, source: Blocks::new(source) })
    }

    fn items(&mut self, input: usize) -> Result<Items, SourceError> {
        let track = self.begin(input)?;
        Ok(items(StoreReader::new(&self.store, &[track], Pressure::Everything)?))
    }
}
