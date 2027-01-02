//! The samples of a span of a series, in the type they were recorded in (FILE-16).
//!
//! Each run the lane shows is read over the part it shows. The samples are laid on one grid of frames, and every frame
//! nobody recorded is `missing`, never zero. The layout comes from the chunk heads alone, so a shape's counts are exact
//! before a sample is read.

mod blocks;
mod channels;
mod spread;
mod wave;

pub(crate) use wave::waves;

use crate::about::{self, text};
use crate::opened::Sources;
use crate::{OpenError, Opened, Origin};
use core::ops::{Range, RangeInclusive};
use eventfull_export_arrow::RUN_FACT;
use eventfull_export_host::api::{
    DataOwned, FactOwned, FrameGrid, LossOwned, Place, Ratio, ScalarOwned, Scale, ShapeOwned, Stored, TrackOwned, ValuesOwned,
};
use eventfull_export_host::{Source, SourceError};
use eventfull_store::StoreError;
use eventfull_time::{Tick, TickSpan};
use sw_api_types::{RunId, TrackId};
use sw_capture::{Captures, ClockPlace};
use sw_exports_api::{ExportRefused, SeriesExportOwned};
use sw_reader::{SamplePiece, SampleReader, SamplesError, is_numbers, unit_of};
use ww_si::Count;
use ww_si::Magnitude;
use ww_si::exact_units::{Index, Ratio64};
use ww_si::units::{Channel, Frame};
use ww_tape::ElementDesc;
use ww_tape::samples::{Sample, Scalar};

/// Most values of one block: at 8 bytes each, half of what the contract allows.
const VALUES_A_BLOCK_MAX: usize = 1 << 16;
/// All of the session's time. Half of the clock's range each way, so a shift between two clocks stays in it.
const EVERYTHING: (Tick, Tick) = (Tick(i64::MIN / 2), Tick(i64::MAX / 2));
/// The stored bits of the whole numbers that go out in three bytes.
const I24_BITS: RangeInclusive<u8> = 17..=24;
/// Ticks a second of the session's clock.
const TICK_RATE: Ratio = Ratio { num: 1_000_000_000, den: 1 };

/// A track as the contract names it, read without its samples.
pub(crate) struct Heads {
    /// As columns of samples.
    pub(crate) samples: TrackOwned,
    /// As the blocks the store holds, or why it does not go out so.
    pub(crate) blocks: Result<TrackOwned, &'static str>,
}

/// All of `track` as the contract names it: what an offer asks each format of samples about.
///
/// # Errors
///
/// The sentence that says why the track is not exported as samples.
pub(crate) fn head(captures: &Captures, track: TrackId) -> Result<Heads, &'static str> {
    let nobody = Origin::default();
    let every: &[Index<Channel, u16>] = &[];
    match lay(captures, track, (None, every)) {
        Ok(layout) => Ok(Heads {
            samples: layout.track_of(captures, &nobody),
            blocks: layout.blocks_head(captures, &nobody),
        }),
        Err(OpenError::Refused(ExportRefused::MixedRates)) => Err("Its runs have different sample rates: take a span of one."),
        Err(OpenError::Refused(ExportRefused::TooShort { .. })) => Err("It holds no sample yet."),
        Err(OpenError::Refused(ExportRefused::WrongTrack)) => Err("Its runs are in different units: take a span of one."),
        Err(OpenError::NotSeries) => Err("Samples are written of a series of numbers, such as a sound or an ADC channel."),
        Err(_) => Err("The series did not read."),
    }
}

/// The runs of all of `track` as [head] names it, each on its own.
pub(crate) fn run_heads(captures: &Captures, track: TrackId) -> Result<Vec<TrackOwned>, OpenError> {
    let layouts = lay_runs(captures, track, (None, &[]))?;
    layouts.iter().map(|layout| layout.run_of(captures, &Origin::default())).collect()
}

/// Whether `asked` can be read, as far as that is known without reading the samples.
pub(crate) fn check(captures: &Captures, asked: &SeriesExportOwned) -> Result<(), OpenError> {
    layout_of(captures, asked).map(drop)
}

/// The samples `asked` names in `captures`, which come from `origin`.
pub(crate) fn open(captures: &Captures, asked: &SeriesExportOwned, origin: &Origin) -> Result<Opened, OpenError> {
    let layout = layout_of(captures, asked)?;
    let track = layout.track_of(captures, origin);
    let title = track.name.clone();
    let has_blocks = layout.blocks_off().is_none();
    let opened = Opened::of(title, Box::new(SeriesSource::new(track, layout)));
    let given = (captures.clone(), asked.clone(), origin.clone());
    let (captures, asked, origin) = given.clone();
    let opened = opened.with_runs(move || runs(&captures, &asked, &origin));
    if !has_blocks {
        return Ok(opened);
    }
    let (captures, asked, origin) = given;
    Ok(opened.with_blocks(move || blocks::open(&captures, &asked, &origin)))
}

/// A source for each run that holds samples of what `asked` names, in time's order.
fn runs(captures: &Captures, asked: &SeriesExportOwned, origin: &Origin) -> Result<Sources, OpenError> {
    let layouts = lay_runs(captures, asked.track.track, (about::span(asked.span)?, &asked.channels))?;
    let source = |layout: Layout| {
        let track = layout.run_of(captures, origin)?;
        Ok(Box::new(SeriesSource::new(track, layout)) as Box<dyn Source>)
    };
    layouts.into_iter().map(source).collect()
}

/// The layout of what `asked` names.
fn layout_of(captures: &Captures, asked: &SeriesExportOwned) -> Result<Layout, OpenError> {
    let channels: &[Index<Channel, u16>] = &asked.channels;
    lay(captures, asked.track.track, (about::span(asked.span)?, channels))
}

/// What one run holds of the series.
struct Run {
    id: RunId,
    samples: SampleReader,
    /// How far off its values may be, sample for sample, where the app kept that.
    deviations: Option<SampleReader>,
    /// Where the run's clock sits on the session's.
    place: ClockPlace,
}

/// Unbroken samples of one run, at one scale.
#[derive(Clone, Copy)]
struct Piece {
    /// The run, as a place in [Layout::runs].
    run: usize,
    /// Its samples, on the session's clock.
    samples: SamplePiece,
    /// The frame the first stands at.
    at: u64,
}

/// How the stored numbers become values.
struct Scaling {
    stored: Stored,
    /// The exact scale of every channel; none where the stored number is the value.
    scale: Option<Scale>,
    /// Whether the samples go out scaled to 64-bit floats.
    rounded: bool,
}

/// Where everything of an export stands.
struct Layout {
    label: String,
    runs: Vec<Run>,
    pieces: Vec<Piece>,
    /// The channels of the series written, rising.
    channels: Vec<usize>,
    scaling: Scaling,
    span: Option<TickSpan>,
    start: i64,
    first: i64,
    rate: Ratio,
    frames: Count<Frame, u64>,
}

/// What is told of samples that did not lay out.
fn not_laid(error: SamplesError) -> OpenError {
    match error {
        SamplesError::Store(error) => OpenError::Store(error),
        SamplesError::Damaged(damage) => OpenError::Store(StoreError::Damaged(damage)),
        SamplesError::TooManyPieces { .. } => OpenError::Refused(ExportRefused::Unfit),
        SamplesError::NoFile | SamplesError::Steps(_) => OpenError::Samples(error),
        _ => OpenError::NotSeries,
    }
}

impl Run {
    /// What run `id` holds of `track`.
    fn open(captures: &Captures, id: RunId, track: TrackId) -> Result<Self, OpenError> {
        let place = captures.place_of(id).map_err(OpenError::Lane)?.ok_or(OpenError::NotSeries)?;
        // TODO(FILE-38): S7 writes samples of other steps
        let place = place.at.of_nanoseconds("an export").map_err(|steps| OpenError::Lane(steps.into()))?;
        let samples = SampleReader::open(captures.store(), id, track).map_err(not_laid)?;
        Ok(Self {
            id,
            samples,
            deviations: spread::deviations(captures, id, track)?,
            place,
        })
    }

    /// The pieces of its samples that lie in `part` of the session's clock, added to `pieces` as run `run`.
    fn pieces_in(&self, run: usize, part: TickSpan, pieces: &mut Vec<Piece>) -> Result<(), OpenError> {
        let found = self.samples.pieces(part, self.place).map_err(not_laid)?;
        if pieces.len().saturating_add(found.len()) > sw_reader::PIECES_MAX {
            return Err(OpenError::Refused(ExportRefused::Unfit));
        }
        pieces.extend(found.into_iter().map(|samples| Piece { run, samples, at: 0 }));
        Ok(())
    }
}

/// The runs that draw `track` over `span`, and the pieces of samples each shows of it.
fn gather(captures: &Captures, track: TrackId, span: TickSpan) -> Result<(Vec<Run>, Vec<Piece>), OpenError> {
    let (mut runs, mut pieces) = (Vec::<Run>::new(), Vec::new());
    for (id, part) in sw_jobs::series::shown_over(captures, track, span).map_err(OpenError::Store)? {
        let known = runs.iter().position(|run| run.id == id);
        let at = if let Some(at) = known {
            at
        } else {
            runs.push(Run::open(captures, id, track)?);
            runs.len() - 1
        };
        let run = runs.get(at).ok_or(OpenError::NotSeries)?;
        run.pieces_in(at, part, &mut pieces)?;
    }
    pieces.sort_by_key(|piece| piece.samples.start);
    Ok((runs, pieces))
}

/// The channels written of `runs`, once they are found to go together: one rate, one unit, and all real or all complex.
fn common(runs: &[Run], first: &Run, asked: &[Index<Channel, u16>]) -> Result<Vec<usize>, OpenError> {
    if runs
        .iter()
        .any(|run| run.samples.period() != first.samples.period() || run.samples.parts() != first.samples.parts())
    {
        return Err(OpenError::Refused(ExportRefused::MixedRates));
    }
    if runs.iter().any(|run| unit_of(run.samples.def()) != unit_of(first.samples.def())) {
        return Err(OpenError::Refused(ExportRefused::WrongTrack));
    }
    let held = runs.iter().map(|run| run.samples.channels()).min().unwrap_or(0);
    if asked.is_empty() && runs.iter().any(|run| run.samples.channels() != held) {
        // every channel is asked for, and a run lacks one
        let channel = Index::new(u16::try_from(held).unwrap_or(u16::MAX));
        return Err(OpenError::Refused(ExportRefused::NoChannel { channel }));
    }
    about::channels(asked, held)
}

/// The channels asked for; none for all.
type AskedChannels<'a> = &'a [Index<Channel, u16>];

/// The runs of `track` that hold samples of `span`, their pieces in time's order, and the channels `asked` of them.
fn read_heads(
    captures: &Captures,
    track: TrackId,
    (span, asked): (Option<TickSpan>, AskedChannels<'_>),
) -> Result<(Vec<Run>, Vec<Piece>, Vec<usize>), OpenError> {
    if !about::is(captures, track, is_numbers) {
        return Err(OpenError::NotSeries);
    }
    let everything = TickSpan::new(EVERYTHING.0, EVERYTHING.1).ok_or(OpenError::NotSeries)?;
    let (runs, pieces) = gather(captures, track, span.unwrap_or(everything))?;
    let first = pieces.first().and_then(|piece| runs.get(piece.run));
    let first = first.ok_or(OpenError::Refused(ExportRefused::TooShort { min: Count::new(1) }))?;
    let channels = common(&runs, first, asked)?;
    Ok((runs, pieces, channels))
}

/// The layout of `track` over `span` with the channels `asked`.
fn lay(captures: &Captures, track: TrackId, (span, asked): (Option<TickSpan>, AskedChannels<'_>)) -> Result<Layout, OpenError> {
    let (runs, pieces, channels) = read_heads(captures, track, (span, asked))?;
    let first = pieces.first().and_then(|piece| runs.get(piece.run)).ok_or(OpenError::NotSeries)?;
    let label = about::name(captures, track, first.samples.def());
    laid(label, (runs, pieces, channels), span)
}

/// The same with a layout for each run, whose frame 0 is its first sample. Its numbers go out as stored, else not at all.
fn lay_runs(captures: &Captures, track: TrackId, asked: (Option<TickSpan>, AskedChannels<'_>)) -> Result<Vec<Layout>, OpenError> {
    let (runs, pieces, channels) = read_heads(captures, track, asked)?;
    let mut layouts = Vec::with_capacity(runs.len());
    for (at, run) in runs.into_iter().enumerate() {
        let own: Vec<Piece> = pieces.iter().filter(|piece| piece.run == at).map(|piece| Piece { run: 0, ..*piece }).collect();
        if own.is_empty() {
            continue;
        }
        let label = about::name(captures, track, run.samples.def());
        let layout = laid(label, (vec![run], own, channels.clone()), None)?;
        if layout.scaling.rounded {
            return Err(OpenError::Scales);
        }
        layouts.push(Layout { span: asked.0, ..layout });
    }
    layouts.sort_by_key(|layout| layout.first);
    Ok(layouts)
}

/// The layout of `pieces` of `runs`, which `span` asks for whole: with the frames missing at its ends. Without one it goes
/// from the first sample to the last.
fn laid(
    label: String,
    (runs, mut pieces, channels): (Vec<Run>, Vec<Piece>, Vec<usize>),
    span: Option<TickSpan>,
) -> Result<Layout, OpenError> {
    let head = *pieces.first().ok_or(OpenError::NotSeries)?;
    let first_run = runs.get(head.run).ok_or(OpenError::NotSeries)?;
    let period = first_run.samples.period();
    let rate = Ratio64::new(TICK_RATE.num, TICK_RATE.den).and_then(|second| second.checked_div(period));
    let (num, den) = rate.ok_or(OpenError::NotSeries)?.parts();
    let rate = Ratio { num, den };
    let grid = FrameGrid::through(TICK_RATE, rate, span.map(|span| span.start().0), head.samples.start.0).ok_or(OpenError::NotSeries)?;
    let end = place(&grid, &mut pieces).ok_or(OpenError::NotSeries)?;
    let frames = Count::new(span.map_or(end, |span| end.max(frames_before(period, grid.first(), span.end().0).get())));
    let scaling = scaling(&runs, &pieces);
    Ok(Layout {
        label,
        start: span.map_or(grid.first(), |span| span.start().0),
        first: grid.first(),
        rate,
        runs,
        pieces,
        channels,
        scaling,
        span,
        frames,
    })
}

/// How many frames, a `period` apart and frame 0 at `first`, stand before `tick` for sure. The place of frame 0 is rounded
/// down, so a frame less than one tick before `tick` may stand after it, and is not counted.
fn frames_before(period: Ratio64, first: i64, tick: i64) -> Count<Frame, u64> {
    let (num, den) = period.parts();
    let last = i128::from(tick) - 1 - i128::from(first);
    if last < 0 {
        return Count::new(0);
    }
    let before = (last * i128::from(den)).checked_div_euclid(i128::from(num));
    Count::new(before.map_or(0, |before| u64::try_from(before + 1).unwrap_or(u64::MAX)))
}

/// Sets the frame of each of `pieces`, which are in time's order; the frames up to the end of the last. `None` where the
/// numbers are too large.
fn place(grid: &FrameGrid, pieces: &mut [Piece]) -> Option<u64> {
    pieces.iter_mut().try_fold(0, |end, piece| {
        piece.at = grid.place(piece.samples.start.0, end)?;
        piece.at.checked_add(piece.samples.len)
    })
}

/// How the samples of `pieces` of `runs` go out: as stored with one exact scale, else scaled to doubles.
fn scaling(runs: &[Run], pieces: &[Piece]) -> Scaling {
    let rounded = Scaling { stored: Stored::F64, scale: None, rounded: true };
    let of = |piece: &Piece| runs.get(piece.run).map(|run| (run.samples.element(), piece.samples.scale));
    let Some((element, scale)) = pieces.first().and_then(of) else {
        return rounded;
    };
    if pieces.iter().filter_map(of).any(|other| other != (element, scale)) {
        return rounded;
    }
    let stored = stored_of(&element);
    if scale.to_ratio() == Some((1, 1)) && element.zero.is_none() {
        return Scaling { stored, scale: None, rounded: false };
    }
    match exact(scale, element.zero) {
        Some(scale) => Scaling { stored, scale: Some(scale), rounded: false },
        None => rounded,
    }
}

/// `scale` and `zero` as `stored * factor + offset` in whole numbers of 64 bits.
fn exact(scale: Magnitude, zero: Option<Ratio64>) -> Option<Scale> {
    let (num, den) = scale.to_ratio()?;
    let (zero_num, zero_den) = zero.map_or((0, 1), Ratio64::parts);
    let offset_num = u128::from(zero_num).checked_mul(num)?;
    let offset_den = u128::from(zero_den).checked_mul(den)?;
    let common = gcd(offset_num, offset_den).max(1);
    Some(Scale {
        factor_num: i64::try_from(num).ok()?,
        factor_den: u64::try_from(den).ok()?,
        offset_num: i64::try_from(offset_num / common).ok()?.checked_neg()?,
        offset_den: u64::try_from(offset_den / common).ok()?,
    })
}

/// The greatest common divisor.
fn gcd(a: u128, b: u128) -> u128 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// The contract's name of the type `element` is recorded in.
// spirit-level: allow(function-complexity) one name per type of number, a split would scatter them
fn stored_of(element: &ElementDesc) -> Stored {
    match element.scalar() {
        Scalar::Bool | Scalar::U8 => Stored::U8,
        Scalar::I8 => Stored::I8,
        Scalar::I16 => Stored::I16,
        Scalar::U16 => Stored::U16,
        Scalar::I32 if I24_BITS.contains(&element.bits) => Stored::I24,
        Scalar::I32 => Stored::I32,
        Scalar::U32 => Stored::U32,
        Scalar::I64 => Stored::I64,
        Scalar::U64 => Stored::U64,
        Scalar::F32 => Stored::F32,
        Scalar::F64 => Stored::F64,
    }
}

impl Layout {
    /// The frames nobody recorded.
    fn missing(&self) -> u64 {
        let recorded: u64 = self.pieces.iter().map(|piece| piece.samples.len).sum();
        self.frames.get().saturating_sub(recorded)
    }

    /// The track, which comes from `origin`.
    fn track_of(&self, captures: &Captures, origin: &Origin) -> TrackOwned {
        let mut clock = about::clock(captures);
        clock.start = self.start;
        let mut facts = about::facts(core::slice::from_ref(&self.label), self.span, origin);
        facts.push(FactOwned {
            name: "Sample rate".to_owned(),
            value: ScalarOwned::Ratio { num: i128::from(self.rate.num), den: self.rate.den },
            unit: "Hz".to_owned(),
        });
        if self.scaling.rounded {
            facts.push(text("Values", "scaled to 64-bit floating point"));
        }
        TrackOwned {
            name: self.label.clone(),
            source: origin.file.clone().unwrap_or_default(),
            clock,
            facts,
            shape: ShapeOwned::Samples {
                channels: self.columns().into_iter().chain(self.uncertainty()).collect(),
                stored: self.scaling.stored,
                rate: self.rate,
                first: self.first,
                frames: Some(self.frames.get()),
                missing: Some(self.missing()),
            },
        }
    }

    /// The track of a layout of one run, which `origin` knows: its times count from the start of the run.
    fn run_of(&self, captures: &Captures, origin: &Origin) -> Result<TrackOwned, OpenError> {
        let run = self.runs.first().ok_or(OpenError::NotSeries)?;
        let own = origin.of_run(run.id);
        let known = own.run(run.id);
        let mut track = self.track_of(captures, &own);
        track.clock = about::run_clock(captures, known, self.first)?;
        track.source = own.source(run.samples.def());
        track.facts.extend(known.map(|run| text(RUN_FACT, run.name())));
        Ok(track)
    }

    /// The samples `range` of `piece` in the type that goes out.
    fn read(&self, piece: &Piece, range: Range<u64>) -> Result<ValuesOwned, SourceError> {
        let run = self.runs.get(piece.run).ok_or("a piece of a run that is not held")?;
        let lanes = self.lanes();
        let from = Read { samples: &run.samples, range, lanes: &lanes };
        let values = from.values(run.samples.scalar())?;
        if !self.scaling.rounded {
            return Ok(values);
        }
        let (factor, zero) = (piece.samples.scale.to_f64(), run.samples.zero());
        Ok(ValuesOwned::F64(doubles(values).into_iter().map(|value| (value - zero) * factor).collect()))
    }

    /// No values, of the type that goes out.
    fn empty(&self) -> ValuesOwned {
        match self.scaling.stored {
            Stored::I8 => ValuesOwned::I8(Vec::new()),
            Stored::U8 => ValuesOwned::U8(Vec::new()),
            Stored::I16 => ValuesOwned::I16(Vec::new()),
            Stored::U16 => ValuesOwned::U16(Vec::new()),
            Stored::I24 | Stored::I32 => ValuesOwned::I32(Vec::new()),
            Stored::U32 => ValuesOwned::U32(Vec::new()),
            Stored::I64 => ValuesOwned::I64(Vec::new()),
            Stored::U64 => ValuesOwned::U64(Vec::new()),
            Stored::F32 => ValuesOwned::F32(Vec::new()),
            _ => ValuesOwned::F64(Vec::new()),
        }
    }
}

/// `values` as doubles.
// spirit-level: allow(function-complexity) one conversion per type of number, a split would scatter them
fn doubles(values: ValuesOwned) -> Vec<f64> {
    match values {
        ValuesOwned::I8(v) => v.into_iter().map(f64::from).collect(),
        ValuesOwned::U8(v) => v.into_iter().map(f64::from).collect(),
        ValuesOwned::I16(v) => v.into_iter().map(f64::from).collect(),
        ValuesOwned::U16(v) => v.into_iter().map(f64::from).collect(),
        ValuesOwned::I32(v) => v.into_iter().map(f64::from).collect(),
        ValuesOwned::U32(v) => v.into_iter().map(f64::from).collect(),
        ValuesOwned::I64(v) => v.into_iter().map(|value| value as f64).collect(),
        ValuesOwned::U64(v) => v.into_iter().map(|value| value as f64).collect(),
        ValuesOwned::F32(v) => v.into_iter().map(f64::from).collect(),
        ValuesOwned::F64(v) => v,
        _ => Vec::new(),
    }
}

/// What one read takes.
struct Read<'a> {
    samples: &'a SampleReader,
    range: Range<u64>,
    /// The values of a frame that are written.
    lanes: &'a [usize],
}

impl Read<'_> {
    /// The values, read as `scalar`.
    // spirit-level: allow(function-complexity) one read per type of number, a split would scatter them
    fn values(&self, scalar: Scalar) -> Result<ValuesOwned, SourceError> {
        Ok(match scalar {
            Scalar::Bool => ValuesOwned::U8(self.read::<bool>()?.into_iter().map(u8::from).collect()),
            Scalar::I8 => ValuesOwned::I8(self.read()?),
            Scalar::U8 => ValuesOwned::U8(self.read()?),
            Scalar::I16 => ValuesOwned::I16(self.read()?),
            Scalar::U16 => ValuesOwned::U16(self.read()?),
            Scalar::I32 => ValuesOwned::I32(self.read()?),
            Scalar::U32 => ValuesOwned::U32(self.read()?),
            Scalar::I64 => ValuesOwned::I64(self.read()?),
            Scalar::U64 => ValuesOwned::U64(self.read()?),
            Scalar::F32 => ValuesOwned::F32(self.read()?),
            Scalar::F64 => ValuesOwned::F64(self.read()?),
        })
    }

    /// The written values of the frames of the range, in the type `T`.
    fn read<T: Sample>(&self) -> Result<Vec<T>, SourceError> {
        let frames = usize::try_from(self.range.end.saturating_sub(self.range.start))?;
        let mut out = Vec::with_capacity(frames.saturating_mul(self.lanes.len()));
        self.samples.visit(self.range.clone(), &mut Vec::new(), |_, values: &[T]| {
            for frame in values.chunks_exact(self.samples.lanes().max(1)) {
                out.extend(self.lanes.iter().filter_map(|lane| frame.get(*lane).copied()));
            }
        })?;
        Ok(out)
    }
}

/// A span of a series, given block by block.
struct SeriesSource {
    track: TrackOwned,
    layout: Layout,
    /// The piece read next.
    piece: usize,
    /// Its samples given.
    done: u64,
    /// The frame given next.
    frame: u64,
}

impl SeriesSource {
    /// The samples of `layout`, from its first frame on.
    fn new(track: TrackOwned, layout: Layout) -> Self {
        Self { track, layout, piece: 0, done: 0, frame: 0 }
    }
}

impl Source for SeriesSource {
    fn track(&self) -> &TrackOwned {
        &self.track
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        let Some(piece) = self.layout.pieces.get(self.piece).copied() else {
            let missing = self.layout.frames.get().saturating_sub(self.frame);
            self.frame = self.layout.frames.get();
            return Ok((missing > 0).then(|| DataOwned::Samples { missing, values: self.layout.empty() }));
        };
        let missing = piece.at.saturating_add(self.done).saturating_sub(self.frame);
        let most = (VALUES_A_BLOCK_MAX / self.layout.width().max(1)).max(1) as u64;
        let count = piece.samples.len.saturating_sub(self.done).min(most);
        let start = piece.samples.first.saturating_add(self.done);
        let range = start..start.saturating_add(count);
        let values = self.layout.read(&piece, range.clone())?;
        let values = self.layout.beside(&piece, range, values)?;
        self.done = self.done.saturating_add(count);
        self.frame = piece.at.saturating_add(self.done);
        if self.done >= piece.samples.len {
            (self.piece, self.done) = (self.piece.saturating_add(1), 0);
        }
        Ok(Some(DataOwned::Samples { missing, values }))
    }

    fn losses(&self) -> Vec<LossOwned> {
        if !self.layout.scaling.rounded {
            return Vec::new();
        }
        let columns = u16::try_from(self.layout.lanes().len()).unwrap_or(u16::MAX);
        let loss = |part| eventfull_export_module::losses::scaled_to_double(Place::Part { track: 0, part });
        (0..columns).map(loss).collect()
    }
}
