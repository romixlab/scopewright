//! The samples of a series of numbers: laid out from its index alone, then decoded into buffers the caller gives, on
//! every core of the compute pool that is free (SCR-11, PLAT-88).
//!
//! [SampleReader] reads one track of one run. [SampleReader::pieces] says where the unbroken stretches of a span lie,
//! without a sample read; [SampleReader::decode_into] and [SampleReader::scaled_into] fill one row for each lane.
//! A sample that does not read is an error, never a number.

use crate::series::by_scalar;
use core::ops::Range;
use eventfull_core::{ChainRef, RunId, TrackId};
use eventfull_store::{ChainReader, Damage, HeldRun, ProjectPieces, Store, StoreError};
use std::sync::{Mutex, PoisonError};
use sw_capture::{ClockPlace, Tick, TickSpan};
use sw_session_clock::OtherSteps;
use ww_si::exact_units::Ratio64;
use ww_si::units::{Frame, Item};
use ww_si::{Count, Magnitude};
use ww_tape::samples::Scalar;
use ww_tape::{ElementDesc, ItemNum, ItemsOwned, Sample, SeriesStretch, SeriesTimeline, TrackDefOwned, TrackKindOwned};

/// Most unbroken stretches of samples one read lays out.
pub const PIECES_MAX: usize = 1 << 20;
/// Samples one thread decodes in a row, where chunks end near: many fewer than a long track holds, many more than a
/// thread costs to start on.
const SAMPLES_A_JOB: Count<Item, u64> = Count::new(1 << 18);

/// The samples of a series could not be read.
#[derive(Debug)]
pub enum SamplesError {
    /// The store could not read it.
    Store(StoreError),
    /// The track is no series of numbers on one axis of time.
    NotNumbers,
    /// The file the project keeps the track's samples in is not there.
    NoFile,
    /// A chunk with samples of the range is damaged.
    Damaged(Damage),
    /// The file does not hold these samples: they were pruned, or their chunk is not there yet.
    NotHeld(Range<u64>),
    /// More unbroken stretches than a read lays out.
    TooManyPieces {
        /// The most it lays out.
        max: usize,
    },
    /// Its clock counts in other steps than nanoseconds.
    Steps(OtherSteps),
    /// A sample has no such value.
    NoLane {
        /// The one asked for, 0 the first.
        lane: usize,
        /// How many a sample has.
        lanes: usize,
    },
    /// The buffers given do not fit the samples asked for.
    WrongRoom {
        /// The samples to read.
        samples: Count<Item, u64>,
    },
}

impl core::fmt::Display for SamplesError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            SamplesError::Store(_) => f.write_str("the store could not read the samples"),
            SamplesError::NotNumbers => f.write_str("the track is no series of numbers"),
            SamplesError::NoFile => f.write_str("the file with the track's samples is not beside the project"),
            SamplesError::Damaged(at) => write!(f, "the samples in the {} bytes from byte {} of a piece are damaged", at.len, at.offset),
            SamplesError::NotHeld(range) => write!(f, "the file does not hold samples {} to {}", range.start, range.end),
            SamplesError::TooManyPieces { max } => write!(f, "the samples lie in more than {max} stretches: take a shorter span"),
            SamplesError::Steps(error) => error.fmt(f),
            SamplesError::NoLane { lane, lanes } => write!(f, "a sample has {lanes} values, and value {lane} was asked for"),
            SamplesError::WrongRoom { samples } => write!(f, "each buffer has to hold {} samples", samples.get()),
        }
    }
}

impl core::error::Error for SamplesError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            SamplesError::Store(error) => Some(error),
            _ => None,
        }
    }
}

impl From<StoreError> for SamplesError {
    fn from(error: StoreError) -> Self {
        SamplesError::Store(error)
    }
}

/// Unbroken samples on one grid of time, at one scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplePiece {
    /// The number of its first sample.
    pub first: u64,
    /// How many samples it has.
    pub len: u64,
    /// When its first sample was taken.
    pub start: Tick,
    /// When the sample after its last one would be taken.
    pub end: Tick,
    /// What a stored number is worth in the unit of the track.
    pub scale: Magnitude,
}

impl SamplePiece {
    /// The numbers of its samples.
    pub fn samples(&self) -> Range<u64> {
        self.first..self.first.saturating_add(self.len)
    }

    /// Whether samples are missing between it and `after`, the piece that follows in time. A new scale alone starts a
    /// piece too, where the last one ends, but for a tick of rounding.
    pub fn is_broken_before(&self, after: &Self) -> bool {
        after.start.0.saturating_sub(self.end.0) > 1
    }
}

/// A number a series holds, or a bit.
pub trait Number: Sample + Send + Sync {
    /// It as a double: rounded for whole numbers past 2^53, 1 for a set bit.
    fn as_f64(self) -> f64;
}

/// Makes each type a [Number] by `$as`.
macro_rules! number {
    ($($t:ty),+ => |$value:ident| $as:expr) => {
        $(impl Number for $t {
            fn as_f64(self) -> f64 {
                let $value = self;
                $as
            }
        })+
    };
}

number!(i8, u8, i16, u16, i32, u32, f32, f64 => |value| f64::from(value));
number!(i64, u64 => |value| value as f64);
number!(bool => |value| f64::from(u8::from(value)));

/// Reads the samples of one track of one run.
pub struct SampleReader {
    held: HeldRun,
    track: TrackId,
    def: TrackDefOwned,
    element: ElementDesc,
    channels: usize,
    timeline: SeriesTimeline,
    damage: Vec<Damage>,
}

impl core::fmt::Debug for SampleReader {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SampleReader")
            .field("track", &self.track)
            .field("stretches", &self.timeline.stretches().len())
            .finish_non_exhaustive()
    }
}

/// Whether `def` is a series of numbers, or of pairs of them, on one axis of time.
pub fn is_numbers(def: &TrackDefOwned) -> bool {
    matches!(&def.kind, TrackKindOwned::Series(grid) if grid.axes.is_empty() && grid.channels.0 > 0)
        && matches!(&def.items, ItemsOwned::Numbers { element, .. } if (1..=2).contains(&element.parts.0))
}

/// The symbol of the unit of the numbers of `def`; empty without one.
pub fn unit_of(def: &TrackDefOwned) -> String {
    match &def.items {
        ItemsOwned::Numbers { unit: Some(unit), .. } => eventfull_field::unit_symbol(unit),
        _ => String::new(),
    }
}

impl SampleReader {
    /// The samples run `run` of `store` holds of `track`: the index is read, no sample.
    ///
    /// # Errors
    ///
    /// [SamplesError::NotNumbers] for a track of anything else, [SamplesError::NoFile] when its samples lie in a file that
    /// is not there, [SamplesError::Store] when the run or that file does not read.
    pub fn open(store: &Store, run: RunId, track: TrackId) -> Result<Self, SamplesError> {
        let mut held = store.read_run(run)?;
        // before its definition, which lies in the same file; and without its own chain the track would read from the
        // run's, as if it held nothing
        if held.missing.contains(&ChainRef::Stream(track)) {
            return Err(SamplesError::NoFile);
        }
        let failed = held
            .failed
            .iter()
            .position(|(chain, _)| [ChainRef::Stream(track), ChainRef::Shared].contains(chain));
        if let Some(at) = failed {
            return Err(SamplesError::Store(held.failed.swap_remove(at).1));
        }
        let described = store.described(run)?;
        let def = described.track_by_id(track).filter(|def| is_numbers(def)).ok_or(SamplesError::NotNumbers)?.clone();
        let (TrackKindOwned::Series(grid), ItemsOwned::Numbers { element, .. }) = (&def.kind, &def.items) else {
            return Err(SamplesError::NotNumbers);
        };
        let channels = usize::try_from(grid.channels.0).ok().ok_or(SamplesError::NotNumbers)?;
        let element = *element;
        let (timeline, damage) = chain(&held, track).series_timeline(track)?;
        Ok(Self { held, track, def, element, channels, timeline, damage })
    }

    /// The track's definition.
    pub fn def(&self) -> &TrackDefOwned {
        &self.def
    }

    /// What a stored number is.
    pub fn element(&self) -> ElementDesc {
        self.element
    }

    /// The type a stored number is read as.
    pub fn scalar(&self) -> Scalar {
        self.element.scalar()
    }

    /// The ticks from a sample to the next, exact.
    pub fn period(&self) -> Ratio64 {
        self.timeline.period()
    }

    /// How many channels a sample has.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Numbers of one channel in a sample: 2 for I and Q.
    pub fn parts(&self) -> usize {
        if self.element.parts.0 == 2 { 2 } else { 1 }
    }

    /// Numbers in a sample: those of each channel, side by side.
    pub fn lanes(&self) -> usize {
        self.channels.saturating_mul(self.parts())
    }

    /// The stored number that stands for zero.
    pub fn zero(&self) -> f64 {
        self.element.zero.map_or(0.0, |zero| {
            let (num, den) = zero.parts();
            num as f64 / den as f64
        })
    }

    /// The chunks whose place in time does not read: their samples are in no piece.
    pub fn damage(&self) -> &[Damage] {
        &self.damage
    }

    /// The parts of the track's file that did not read so far, whatever they held.
    pub fn file_damage(&self) -> Vec<Damage> {
        self.chain().damage()
    }

    /// The unbroken stretches of samples taken in `span`, in order of time, in session time by `place`,
    /// where the track's clock sits on the session's. The span's end is left out.
    ///
    /// # Errors
    ///
    /// [SamplesError::TooManyPieces] for more than [PIECES_MAX], [SamplesError::Steps] for a clock that counts no nanoseconds.
    pub fn pieces(&self, span: TickSpan, place: ClockPlace) -> Result<Vec<SamplePiece>, SamplesError> {
        // TODO(FILE-38): S3 gives the pieces exact times
        let place = place.of_nanoseconds("what reads its samples").map_err(SamplesError::Steps)?;
        let mut pieces = Vec::new();
        for stretch in self.timeline.stretches() {
            let first = self.first_at(stretch, span.start(), place);
            let end = self.first_at(stretch, span.end(), place);
            if first >= end {
                continue;
            }
            if pieces.len() >= PIECES_MAX {
                return Err(SamplesError::TooManyPieces { max: PIECES_MAX });
            }
            pieces.push(SamplePiece {
                first,
                len: end.saturating_sub(first),
                start: self.tick(stretch, first, place),
                end: self.tick(stretch, end, place),
                scale: stretch.grid.scale,
            });
        }
        pieces.sort_by_key(|piece| piece.start);
        Ok(pieces)
    }

    /// The tick of sample `sample` on the grid of `stretch`, which may be the one past its last.
    fn tick(&self, stretch: &SeriesStretch, sample: u64, place: ClockPlace) -> Tick {
        let tick = stretch.grid.tick(self.period(), ItemNum::new(sample)).unwrap_or(i64::MAX);
        place.to_session(Tick(tick))
    }

    /// The first sample of `stretch` at or after `tick`; its end where there is none.
    fn first_at(&self, stretch: &SeriesStretch, tick: Tick, place: ClockPlace) -> u64 {
        let (mut low, mut high) = (stretch.first_item.get(), stretch.end_item.get());
        while low < high {
            let middle = low + (high - low) / 2;
            if self.tick(stretch, middle, place) < tick {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }

    /// Hands the samples of `range` to `take`, some at a time and in order: how many came before them, and every number
    /// of each. `buffer` is the caller's, kept from read to read.
    ///
    /// # Errors
    ///
    /// [SamplesError] when one of them does not read; `take` has had those before it.
    pub fn visit<T: Sample>(&self, range: Range<u64>, buffer: &mut Vec<T>, mut take: impl FnMut(usize, &[T])) -> Result<(), SamplesError> {
        let lanes = self.lanes().max(1);
        let (mut next, mut whole) = (range.start, true);
        let visited = self
            .chain()
            .visit_samples(self.track, Some(range.clone()), buffer, |first, values: &[T], suspect| {
                whole &= !suspect && first == next;
                if whole {
                    take(usize::try_from(first.saturating_sub(range.start)).unwrap_or(usize::MAX), values);
                    next = next.saturating_add((values.len() / lanes) as u64);
                }
            })?;
        if let Some(damage) = visited.stopped {
            return Err(SamplesError::Damaged(damage));
        }
        if next < range.end {
            return Err(SamplesError::NotHeld(next..range.end));
        }
        Ok(())
    }

    /// Fills `rows` with the stored numbers of the samples of `pieces`, one after another: row `i` with number
    /// `lanes[i]` of each sample. The chunks are decoded in parallel, each straight to its place.
    ///
    /// # Errors
    ///
    /// [SamplesError] when a sample does not read or `T` is not the type of [Self::scalar], and `rows` holds nothing of
    /// use then; [SamplesError::NoLane] and [SamplesError::WrongRoom] for `lanes` or `rows` that do not fit.
    pub fn decode_into<T: Number>(&self, pieces: &[SamplePiece], lanes: &[usize], rows: &mut [&mut [T]]) -> Result<(), SamplesError> {
        self.fill(pieces, lanes, rows, |value: T, _| value)
    }

    /// As [Self::decode_into], each number scaled to the unit of the track.
    ///
    /// # Errors
    ///
    /// As [Self::decode_into].
    pub fn scaled_into(&self, pieces: &[SamplePiece], lanes: &[usize], rows: &mut [&mut [f32]]) -> Result<(), SamplesError> {
        let zero = self.zero();
        by_scalar!(
            self.scalar(),
            T => self.fill(pieces, lanes, rows, |value: T, factor| ((value.as_f64() - zero) * factor) as f32),
            bits => self.fill(pieces, lanes, rows, |value: bool, factor| ((value.as_f64() - zero) * factor) as f32)
        )
    }

    /// Fills `rows` as [Self::decode_into] says, each number through `convert`, which gets the scale of its piece too.
    fn fill<T: Number, O: Send>(
        &self,
        pieces: &[SamplePiece],
        lanes: &[usize],
        rows: &mut [&mut [O]],
        convert: impl Fn(T, f64) -> O + Sync,
    ) -> Result<(), SamplesError> {
        self.check(pieces, lanes, rows)?;
        let mut rest: Vec<&mut [O]> = rows.iter_mut().map(|row| &mut **row).collect();
        let mut jobs = Vec::new();
        for (range, factor) in self.jobs(pieces)? {
            let samples = Count::new(range.end.saturating_sub(range.start));
            let rows: Option<Vec<_>> = rest.iter_mut().map(|row| cut(row, samples)).collect();
            let rows = rows.ok_or(SamplesError::WrongRoom { samples })?;
            jobs.push(Job { range, factor, rows });
        }
        let failed = Mutex::new(None);
        sw_compute::shared().for_each_init(jobs, Vec::new, |buffer, job| {
            // after the first that failed the others are not read
            if failed.lock().unwrap_or_else(PoisonError::into_inner).is_some() {
                return;
            }
            if let Err(error) = self.run(job, lanes, buffer, &convert) {
                failed.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert(error);
            }
        });
        failed.into_inner().unwrap_or_else(PoisonError::into_inner).map_or(Ok(()), Err)
    }

    /// Fails unless every lane of `lanes` is there and every row holds just the samples of `pieces`.
    fn check<O>(&self, pieces: &[SamplePiece], lanes: &[usize], rows: &[&mut [O]]) -> Result<(), SamplesError> {
        if let Some(lane) = lanes.iter().find(|lane| **lane >= self.lanes()) {
            return Err(SamplesError::NoLane { lane: *lane, lanes: self.lanes() });
        }
        let samples = Count::new(pieces.iter().fold(0_u64, |sum, piece| sum.saturating_add(piece.len)));
        if rows.len() != lanes.len() || rows.iter().any(|row| row.len() != room_of(samples)) {
            return Err(SamplesError::WrongRoom { samples });
        }
        Ok(())
    }

    /// The samples of `pieces` cut where chunks end, each with the scale of its piece.
    fn jobs(&self, pieces: &[SamplePiece]) -> Result<Vec<(Range<u64>, f64)>, SamplesError> {
        let chunks = self.chain().chunks(self.track)?;
        let mut jobs = Vec::new();
        for piece in pieces {
            let (factor, end) = (piece.scale.to_f64(), piece.samples().end);
            let mut from = piece.first;
            while from < end {
                let far = from.saturating_add(SAMPLES_A_JOB.get());
                let chunk = chunks.get(chunks.partition_point(|chunk| chunk.end_item() < far));
                // past the last chunk there are only the samples of an open one
                let to = chunk.map_or(end, |chunk| chunk.end_item().min(end));
                jobs.push((from..to, factor));
                from = to;
            }
        }
        Ok(jobs)
    }

    /// Decodes the samples of `job` and puts each number of `lanes` in its row.
    fn run<T: Number, O>(
        &self,
        job: Job<'_, O>,
        lanes: &[usize],
        buffer: &mut Vec<T>,
        convert: &impl Fn(T, f64) -> O,
    ) -> Result<(), SamplesError> {
        let Job { range, factor, mut rows } = job;
        let held = self.lanes().max(1);
        self.visit(range, buffer, |before, values| {
            for (lane, row) in lanes.iter().zip(&mut rows) {
                let to = row.get_mut(before..).unwrap_or_default();
                let from = values.get(*lane..).unwrap_or_default().iter().step_by(held);
                for (to, from) in to.iter_mut().zip(from) {
                    *to = convert(*from, factor);
                }
            }
        })
    }

    /// The least and the greatest value of each part of time, from the summaries the store keeps; samples are read only
    /// where it keeps none. Adds those of the samples of `piece` to `into`, scaled to the unit of the track.
    ///
    /// # Errors
    ///
    /// [SamplesError] when the summaries or the samples do not read, [SamplesError::NoLane] for a lane that is not there.
    pub fn reach(&self, piece: &SamplePiece, axis: PointAxis, lanes: &[usize], into: &mut Reach) -> Result<(), SamplesError> {
        if let Some(lane) = lanes.iter().find(|lane| **lane >= self.lanes()) {
            return Err(SamplesError::NoLane { lane: *lane, lanes: self.lanes() });
        }
        let range = piece.samples();
        let frame = |sample: u64| axis.at.saturating_add(sample.clamp(range.start, range.end) - range.start);
        let across = axis.points(&(frame(range.start)..frame(range.end))).len().max(1);
        let columns = self.chain().series_columns(self.track, range.clone(), across)?;
        let (zero, parts) = (self.zero() * piece.scale.to_f64(), self.parts());
        for (span, stats) in columns.spans.iter().zip(columns.stats.chunks(columns.channels.max(1))) {
            let frames = frame(span.start)..frame(span.end);
            for (lane, line) in lanes.iter().zip(into.iter_mut()).filter(|_| !frames.is_empty()) {
                let Some(stats) = stats.get(lane / parts) else { continue };
                let (Some(least), Some(most)) = (stats.min.get(lane % parts), stats.max.get(lane % parts)) else {
                    continue;
                };
                for at in axis.points(&frames) {
                    widen(line, at, (least - zero, most - zero));
                }
            }
        }
        for bare in columns.uncovered {
            let bare = bare.start.max(range.start)..bare.end.min(range.end);
            by_scalar!(
                self.scalar(),
                T => self.reach_bare::<T>((piece, bare), axis, lanes, into)?,
                bits => self.reach_bare::<bool>((piece, bare), axis, lanes, into)?
            );
        }
        Ok(())
    }

    /// Adds the samples `bare` of `piece`, which no summary covers, to `into`.
    fn reach_bare<T: Number>(
        &self,
        (piece, bare): (&SamplePiece, Range<u64>),
        axis: PointAxis,
        lanes: &[usize],
        into: &mut Reach,
    ) -> Result<(), SamplesError> {
        let (factor, zero, held) = (piece.scale.to_f64(), self.zero(), self.lanes().max(1));
        let mut buffer = Vec::<T>::new();
        for read in axis.reads(piece, bare) {
            let first = axis.at.saturating_add(read.start.saturating_sub(piece.first));
            self.visit(read, &mut buffer, |before, values| {
                for (frame, sample) in (first.saturating_add(before as u64)..).zip(values.chunks_exact(held)) {
                    let at = axis.point(frame);
                    for (lane, line) in lanes.iter().zip(into.iter_mut()) {
                        let Some(value) = sample.get(*lane) else { continue };
                        let value = (value.as_f64() - zero) * factor;
                        widen(line, at, (value, value));
                    }
                }
            })?;
        }
        Ok(())
    }

    fn chain(&self) -> &ChainReader<ProjectPieces> {
        chain(&self.held, self.track)
    }
}

/// Samples one thread decodes in a row, and where they go.
struct Job<'b, O> {
    range: Range<u64>,
    factor: f64,
    rows: Vec<&'b mut [O]>,
}

/// The least and the greatest value of each point, a list for each lane; none for a point without a sample.
pub type Reach = Vec<Vec<Option<(f64, f64)>>>;

/// How the points of a [Reach] lie on the frames of a span: its samples, those missing counted too.
#[derive(Clone, Copy, Debug)]
pub struct PointAxis {
    /// The frame the piece's first sample stands at.
    pub at: u64,
    /// The frames of the span.
    pub frames: Count<Frame, u64>,
    /// How many points it has.
    pub points: usize,
    /// Most samples read for one point where the store keeps no summary, of a longer part its first ones; `None` for all.
    pub samples_a_point_max: Option<Count<Item, u64>>,
}

impl PointAxis {
    /// The point `frame` lies in; the last one past the end.
    pub fn point(&self, frame: u64) -> usize {
        self.edge(frame).min(self.points.saturating_sub(1))
    }

    /// The points `frames` lie in.
    pub fn points(&self, frames: &Range<u64>) -> Range<usize> {
        let last = self.edge(frames.end.saturating_sub(1)).saturating_add(1).min(self.points);
        self.edge(frames.start).min(last)..last
    }

    fn edge(&self, frame: u64) -> usize {
        let point = u128::from(frame) * self.points as u128 / u128::from(self.frames.get().max(1));
        usize::try_from(point).unwrap_or(self.points).min(self.points)
    }

    /// The samples of `bare` to read: all of them, or the first ones of each point where a point has too many.
    fn reads(self, piece: &SamplePiece, bare: Range<u64>) -> impl Iterator<Item = Range<u64>> {
        let a_point = self.frames.get().div_ceil(self.points.max(1) as u64).max(1);
        let most = self.samples_a_point_max.map(Count::get).filter(|most| *most < a_point);
        let first = piece.first;
        let mut from = bare.start;
        core::iter::from_fn(move || {
            if from >= bare.end {
                return None;
            }
            let start = from;
            let Some(most) = most else {
                from = bare.end;
                return Some(start..bare.end);
            };
            let frame = self.at.saturating_add(start.saturating_sub(first));
            from = start.saturating_add(a_point - frame % a_point).min(bare.end);
            Some(start..from.min(start.saturating_add(most)))
        })
    }
}

/// Widens point `at` of `line` to hold `least` and `most`.
fn widen(line: &mut [Option<(f64, f64)>], at: usize, (least, most): (f64, f64)) {
    if let Some(point) = line.get_mut(at).filter(|_| !least.is_nan() && !most.is_nan()) {
        *point = Some(point.map_or((least, most), |(low, high)| (low.min(least), high.max(most))));
    }
}

/// The places of the first `samples` of `row`, which goes on after them; `None` where it has fewer.
fn cut<'b, O>(row: &mut &'b mut [O], samples: Count<Item, u64>) -> Option<&'b mut [O]> {
    let (now, later) = core::mem::take(row).split_at_mut_checked(room_of(samples))?;
    *row = later;
    Some(now)
}

/// `samples` as a length in memory; more than any memory holds where it is none.
fn room_of(samples: Count<Item, u64>) -> usize {
    usize::try_from(samples.get()).unwrap_or(usize::MAX)
}

/// The chain of `held` with the samples of `track`: its stream file, else the run's own chain.
fn chain(held: &HeldRun, track: TrackId) -> &ChainReader<ProjectPieces> {
    held.streams.get(&track).unwrap_or(&held.events)
}

#[cfg(test)]
mod tests;
