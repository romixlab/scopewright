//! The samples of a span of a series, in the type they were recorded in (FILE-16).
//!
//! Each run the lane shows is read over the part it shows. The samples are laid on one grid of frames, and every frame
//! nobody recorded is `missing`, never zero. The layout comes from the chunk heads alone, so a shape's counts are exact
//! before a sample is read.

use crate::about::{self, text};
use crate::{OpenError, Opened, Origin};
use core::ops::{Range, RangeInclusive};
use eventfull_export_host::api::{
    ChannelOwned, DataOwned, FactOwned, LossOwned, Place, Ratio, ScalarOwned, Scale, ShapeOwned, Stored, TrackOwned, ValuesOwned,
};
use eventfull_export_host::{Source, SourceError};
use eventfull_store::{ChainReader, HeldRun, ProjectPieces};
use eventfull_time::{Tick, TickSpan};
use sw_api_types::{RunId, TrackId};
use sw_capture::Captures;
use sw_session_api::{ExportRefused, SeriesExportOwned};
use ww_si::Count;
use ww_si::Magnitude;
use ww_si::exact_units::{Index, Ratio64};
use ww_si::units::{Channel, Frame};
use ww_tape::samples::{Sample, Scalar};
use ww_tape::{ElementDesc, ItemNum, ItemsOwned, SeriesStretch, SeriesTimeline, TrackDefOwned, TrackKindOwned};

/// Most values of one block: at 8 bytes each, half of what the contract allows.
const VALUES_A_BLOCK_MAX: usize = 1 << 16;
/// Most unbroken stretches of samples one export reads.
const PIECES_MAX: usize = 1 << 20;
/// All of the session's time. Half of the clock's range each way, so a shift between two clocks stays in it.
const EVERYTHING: (Tick, Tick) = (Tick(i64::MIN / 2), Tick(i64::MAX / 2));
/// The stored bits of the whole numbers that go out in three bytes.
const I24_BITS: RangeInclusive<u8> = 17..=24;
/// Ticks a second of the session's clock.
const TICK_HZ: u64 = 1_000_000_000;

/// All of `track` as the contract names it, read without its samples: what an offer asks each format of samples about.
///
/// # Errors
///
/// The sentence that says why the track is not exported as samples.
pub(crate) fn head(captures: &Captures, track: TrackId) -> Result<TrackOwned, &'static str> {
    let nobody = Origin { project: String::new(), file: None, app: String::new() };
    let every: &[Index<Channel, u16>] = &[];
    match lay(captures, track, (None, every)) {
        Ok(layout) => Ok(layout.track_of(captures, &nobody)),
        Err(OpenError::Refused(ExportRefused::MixedRates)) => Err("Its runs have different sample rates: take a span of one."),
        Err(OpenError::Refused(ExportRefused::TooShort { .. })) => Err("It holds no sample yet."),
        Err(OpenError::Refused(ExportRefused::WrongTrack)) => Err("Its runs are in different units: take a span of one."),
        Err(OpenError::NotSeries) => Err("Samples are written of a series of numbers, such as a sound or an ADC channel."),
        Err(_) => Err("The series did not read."),
    }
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
    Ok(Opened::of(title, Box::new(SeriesSource { track, layout, piece: 0, done: 0, frame: 0 })))
}

/// The layout of what `asked` names.
fn layout_of(captures: &Captures, asked: &SeriesExportOwned) -> Result<Layout, OpenError> {
    let channels: &[Index<Channel, u16>] = &asked.channels;
    lay(captures, asked.track.track, (about::span(asked.span)?, channels))
}

/// What one run holds of the series.
struct Run {
    id: RunId,
    held: HeldRun,
    def: TrackDefOwned,
    element: ElementDesc,
    /// Ticks from a sample to the next.
    period: Ratio64,
    channels: usize,
    /// Ticks to add to the run's clock to stand on the session's.
    shift: i64,
}

/// Unbroken samples of one run, at one scale.
#[derive(Clone, Copy)]
struct Piece {
    /// The run, as a place in [Layout::runs].
    run: usize,
    /// The first sample read.
    first: u64,
    /// How many.
    len: u64,
    /// The tick of the first on the session's clock.
    tick: i64,
    /// The frame the first stands at.
    at: u64,
    scale: Magnitude,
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
    track: TrackId,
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

/// The chain of `held` that holds `track`'s samples: its stream file, else the run's own chain.
fn chain(held: &HeldRun, track: TrackId) -> &ChainReader<ProjectPieces> {
    held.streams.get(&track).unwrap_or(&held.events)
}

/// Whether `def` is a series of numbers on one axis of time.
fn is_numbers(def: &TrackDefOwned) -> bool {
    matches!(&def.kind, TrackKindOwned::Series(grid) if grid.axes.is_empty())
        && matches!(&def.items, ItemsOwned::Numbers { element, .. } if (1..=2).contains(&element.parts.0))
}

impl Run {
    /// What run `id` holds of `track`.
    fn open(captures: &Captures, id: RunId, track: TrackId) -> Result<Self, OpenError> {
        let place = captures.place_of(id).map_err(OpenError::Lane)?.ok_or(OpenError::NotSeries)?;
        let described = captures.store().described(id).map_err(OpenError::Store)?;
        let def = described.track_by_id(track).filter(|def| is_numbers(def)).ok_or(OpenError::NotSeries)?.clone();
        let (TrackKindOwned::Series(grid), ItemsOwned::Numbers { element, .. }) = (&def.kind, &def.items) else {
            return Err(OpenError::NotSeries);
        };
        let channels = usize::try_from(grid.channels.0).ok().filter(|n| *n > 0).ok_or(OpenError::NotSeries)?;
        let (element, period) = (*element, grid.period);
        let held = captures.store().read_run(id).map_err(OpenError::Store)?;
        Ok(Self { id, held, def, element, period, channels, shift: place.shift.0 })
    }

    /// The pieces of its samples that lie in `part` of the session's clock, added to `pieces` as run `run`.
    fn pieces_in(&self, (run, track): (usize, TrackId), part: TickSpan, pieces: &mut Vec<Piece>) -> Result<(), OpenError> {
        let (timeline, _) = chain(&self.held, track).series_timeline(track).map_err(OpenError::Store)?;
        for stretch in timeline.stretches() {
            let from = self.first_at(&timeline, stretch, part.start().0);
            let to = self.first_at(&timeline, stretch, part.end().0);
            if from >= to {
                continue;
            }
            if pieces.len() >= PIECES_MAX {
                return Err(OpenError::Refused(ExportRefused::Unfit));
            }
            let tick = self.tick(&timeline, ItemNum::new(from)).ok_or(OpenError::NotSeries)?;
            pieces.push(Piece {
                run,
                first: from,
                len: to - from,
                tick,
                at: 0,
                scale: stretch.grid.scale,
            });
        }
        Ok(())
    }

    /// The tick of `sample` on the session's clock.
    fn tick(&self, timeline: &SeriesTimeline, sample: ItemNum) -> Option<i64> {
        timeline.tick(sample).map(|tick| tick.saturating_add(self.shift))
    }

    /// The first sample of `stretch` at or after `tick`; its end where there is none.
    fn first_at(&self, timeline: &SeriesTimeline, stretch: &SeriesStretch, tick: i64) -> u64 {
        let (mut low, mut high) = (stretch.first_item.get(), stretch.end_item.get());
        while low < high {
            let middle = low + (high - low) / 2;
            if self.tick(timeline, ItemNum::new(middle)).is_some_and(|at| at < tick) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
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
        run.pieces_in((at, track), part, &mut pieces)?;
    }
    pieces.sort_by_key(|piece| piece.tick);
    Ok((runs, pieces))
}

/// The symbol of the unit of the series `def`; empty without one.
fn unit_of(def: &TrackDefOwned) -> String {
    match &def.items {
        ItemsOwned::Numbers { unit: Some(unit), .. } => eventfull_field::unit_symbol(unit),
        _ => String::new(),
    }
}

/// The channels written of `runs`, once they are found to go together: one rate, one unit, and all real or all complex.
fn common(runs: &[Run], first: &Run, asked: &[Index<Channel, u16>]) -> Result<Vec<usize>, OpenError> {
    if runs.iter().any(|run| run.period != first.period || run.element.parts != first.element.parts) {
        return Err(OpenError::Refused(ExportRefused::MixedRates));
    }
    if runs.iter().any(|run| unit_of(&run.def) != unit_of(&first.def)) {
        return Err(OpenError::Refused(ExportRefused::WrongTrack));
    }
    let held = runs.iter().map(|run| run.channels).min().unwrap_or(0);
    if asked.is_empty() && runs.iter().any(|run| run.channels != held) {
        // every channel is asked for, and a run lacks one
        let channel = Index::new(u16::try_from(held).unwrap_or(u16::MAX));
        return Err(OpenError::Refused(ExportRefused::NoChannel { channel }));
    }
    about::channels(asked, held)
}

/// The layout of `track` over `span` with the channels `asked`.
fn lay(captures: &Captures, track: TrackId, (span, asked): (Option<TickSpan>, &[Index<Channel, u16>])) -> Result<Layout, OpenError> {
    if !about::is(captures, track, is_numbers) {
        return Err(OpenError::NotSeries);
    }
    let everything = TickSpan::new(EVERYTHING.0, EVERYTHING.1).ok_or(OpenError::NotSeries)?;
    let (runs, mut pieces) = gather(captures, track, span.unwrap_or(everything))?;
    let short = || OpenError::Refused(ExportRefused::TooShort { min: Count::new(1) });
    let head = *pieces.first().ok_or_else(short)?;
    let first_run = runs.get(head.run).ok_or_else(short)?;
    let period = first_run.period;
    let channels = common(&runs, first_run, asked)?;
    let grid = Grid::of(period, span.map(|span| span.start().0), head.tick).ok_or(OpenError::NotSeries)?;
    let end = grid.place(&mut pieces);
    let frames = span.map_or(end, |span| end.max(grid.frames_before(span.end().0)));
    let scaling = scaling(&runs, &pieces);
    let rate = Ratio64::new(TICK_HZ, 1).and_then(|second| second.checked_div(period)).ok_or(OpenError::NotSeries)?;
    let (num, den) = rate.parts();
    Ok(Layout {
        track,
        label: about::name(captures, track, &first_run.def),
        start: span.map_or(grid.first, |span| span.start().0),
        first: grid.first,
        rate: Ratio { num, den },
        runs,
        pieces,
        channels,
        scaling,
        span,
        frames,
    })
}

/// The grid of frames: where frame 0 stands and how far apart they are.
struct Grid {
    first: i64,
    /// From a frame to the next: so many ticks, over so many frames.
    period: (i128, i128),
}

impl Grid {
    /// The grid of `period` through the sample at `tick`, its frame 0 the first one at or after `start`, else `tick`.
    fn of(period: Ratio64, start: Option<i64>, tick: i64) -> Option<Self> {
        let (num, den) = period.parts();
        let (num, den) = (i128::from(num), i128::from(den));
        if num == 0 {
            return None;
        }
        // A sample's tick is its place rounded down: it stands before `tick + 1`.
        let before = start.map_or(0, |start| ((i128::from(tick) + 1 - i128::from(start)) * den - 1).div_euclid(num));
        let first = i64::try_from(i128::from(tick) - before * num / den).ok()?;
        Some(Self { first, period: (num, den) })
    }

    /// Sets the frame of each of `pieces`, which are in time's order; the frames up to the end of the last.
    fn place(&self, pieces: &mut [Piece]) -> Count<Frame, u64> {
        let (num, den) = self.period;
        let mut end = 0;
        for piece in pieces {
            let ticks = i128::from(piece.tick) - i128::from(self.first);
            let nearest = (ticks * den * 2 + num).div_euclid(num * 2);
            // A grid that drifted by under a frame never takes a sample's place from another.
            piece.at = u64::try_from(nearest).unwrap_or(0).max(end);
            end = piece.at.saturating_add(piece.len);
        }
        Count::new(end)
    }

    /// How many frames stand before `tick`, each at its place rounded down, as a sample's tick is.
    fn frames_before(&self, tick: i64) -> Count<Frame, u64> {
        let (num, den) = self.period;
        let last = i128::from(tick) - 1 - i128::from(self.first);
        if last < 0 {
            return Count::new(0);
        }
        Count::new(u64::try_from((last * den).div_euclid(num) + 1).unwrap_or(u64::MAX))
    }
}

/// How the samples of `pieces` of `runs` go out: as stored with one exact scale, else scaled to doubles.
fn scaling(runs: &[Run], pieces: &[Piece]) -> Scaling {
    let rounded = Scaling { stored: Stored::F64, scale: None, rounded: true };
    let of = |piece: &Piece| runs.get(piece.run).map(|run| (run.element, piece.scale));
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
    /// Values side by side in one frame: each channel written, and of a complex one its two parts.
    fn lanes(&self) -> Vec<usize> {
        let parts = self.parts();
        self.channels
            .iter()
            .flat_map(|channel| (0..parts).map(move |part| channel * parts + part))
            .collect()
    }

    /// Numbers of one channel in a sample: 2 for I and Q.
    fn parts(&self) -> usize {
        self.runs.first().map_or(1, |run| if run.element.parts.0 == 2 { 2 } else { 1 })
    }

    /// The channels of the contract.
    fn columns(&self) -> Vec<ChannelOwned> {
        let Some(run) = self.runs.first() else { return Vec::new() };
        let unit = unit_of(&run.def);
        let sound = sw_sound::is_sound(&run.def);
        let mut about = Vec::new();
        if run.element.scalar() == Scalar::Bool {
            about.push("A boolean: 1 for true, 0 for false.");
        }
        if self.scaling.rounded {
            about.push("Scaled to 64-bit floating point: the stored numbers have no one exact scale.");
        }
        let description = about.join(" ");
        let parts = self.parts();
        let column = |lane: usize| {
            let name = sw_sound::channel_name(lane / parts, (run.channels, sound));
            let part = if parts == 2 {
                [" I", " Q"].get(lane % parts).copied()
            } else {
                None
            };
            ChannelOwned {
                name: format!("{name}{}", part.unwrap_or_default()),
                unit: unit.clone(),
                description: description.clone(),
                scale: self.scaling.scale,
            }
        };
        self.lanes().into_iter().map(column).collect()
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
        let recorded: u64 = self.pieces.iter().map(|piece| piece.len).sum();
        TrackOwned {
            name: self.label.clone(),
            source: origin.file.clone().unwrap_or_default(),
            clock,
            facts,
            shape: ShapeOwned::Samples {
                channels: self.columns(),
                stored: self.scaling.stored,
                rate: self.rate,
                first: self.first,
                frames: Some(self.frames.get()),
                missing: Some(self.frames.get().saturating_sub(recorded)),
            },
        }
    }

    /// The samples `range` of `piece` in the type that goes out.
    fn read(&self, piece: &Piece, range: Range<u64>) -> Result<ValuesOwned, SourceError> {
        let run = self.runs.get(piece.run).ok_or("a piece of a run that is not held")?;
        let lanes = self.lanes();
        let from = Read {
            reader: chain(&run.held, self.track),
            track: self.track,
            range,
            lanes: &lanes,
            held: run.channels * self.parts(),
        };
        let values = from.values(run.element.scalar())?;
        if !self.scaling.rounded {
            return Ok(values);
        }
        let factor = piece.scale.to_f64();
        let zero = run.element.zero.map_or(0.0, |zero| {
            let (num, den) = zero.parts();
            num as f64 / den as f64
        });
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
    reader: &'a ChainReader<ProjectPieces>,
    track: TrackId,
    range: Range<u64>,
    /// The values of a frame that are written.
    lanes: &'a [usize],
    /// The values a frame holds.
    held: usize,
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
        let read = self.reader.samples::<T>(self.track, Some(self.range.clone()))?;
        let frames = usize::try_from(self.range.end.saturating_sub(self.range.start))?;
        let whole = read.runs.first().filter(|run| {
            read.runs.len() == 1 && run.first_index == self.range.start && run.values.len() == frames.saturating_mul(self.held)
        });
        let run = whole.ok_or("samples of the series do not read: the file is damaged or they were pruned")?;
        let mut out = Vec::with_capacity(frames.saturating_mul(self.lanes.len()));
        for frame in run.values.chunks_exact(self.held.max(1)) {
            out.extend(self.lanes.iter().filter_map(|lane| frame.get(*lane).copied()));
        }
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
        let most = (VALUES_A_BLOCK_MAX / self.layout.lanes().len().max(1)).max(1) as u64;
        let count = piece.len.saturating_sub(self.done).min(most);
        let start = piece.first.saturating_add(self.done);
        let values = self.layout.read(&piece, start..start.saturating_add(count))?;
        self.done = self.done.saturating_add(count);
        self.frame = piece.at.saturating_add(self.done);
        if self.done >= piece.len {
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
