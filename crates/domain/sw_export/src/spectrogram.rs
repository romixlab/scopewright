//! The levels of a span of a spectrogram as they are stored: at each step of time a level of each frequency (FILE-15).
//!
//! The steps of every run the lane shows are given in order of time, each run over the part it shows. A step that was not
//! computed is a wider distance between two times, never a level.

use crate::about::{self, fact, text};
use crate::{OpenError, Opened, Origin};
use core::ops::Range;
use eventfull_export_host::api::{
    AxisOwned, ChannelOwned, DataOwned, FactOwned, GridStepsOwned, ScalarOwned, Scale, ShapeOwned, Stored, TrackOwned, ValuesOwned,
};
use eventfull_export_host::{Source, SourceError};
use eventfull_store::{GridIndex, GridShape, GridValue, GridValues, HeldRun};
use eventfull_time::{Tick, TickSpan};
use std::sync::Arc;
use sw_api_types::{RunId, TrackId};
use sw_capture::{Captures, ClockPlace};
use sw_exports_api::{ExportRefused, SpectrogramExport};
use sw_sound::is_spectrogram;
use ww_si::Count;
use ww_tape::AxisCoordsOwned;
use ww_tape::samples::Scalar;

/// Most values of one block, unless one step has more: at 4 bytes each and a time each, half of what the contract allows.
const VALUES_A_BLOCK_MAX: usize = 1 << 16;
/// Most values read from the store at once, unless one step has more: a chunk of it holds many steps of few frequencies, so
/// smaller reads would decode each many times.
const VALUES_A_READ_MAX: usize = 1 << 23;
/// Most bytes of a step: half a block of the contract.
const STEP_BYTES_MAX: usize = eventfull_export_host::api::BLOCK_BYTES_MAX / 2;
/// Most unbroken stretches of steps one export reads.
const PIECES_MAX: usize = 1 << 20;
/// All of the session's time. Half of the clock's range each way, so a shift between two clocks stays in it.
const EVERYTHING: (Tick, Tick) = (Tick(i64::MIN / 2), Tick(i64::MAX / 2));
/// Why another track is not exported as a spectrogram.
const NO_GRID: &str = "Levels over time and frequency are written of a spectrogram's lane: Analyse, Spectrogram makes one.";

/// A run that draws the lane.
struct Run {
    id: RunId,
    held: HeldRun,
    index: Arc<GridIndex>,
    /// Where the run's clock sits on the session's.
    place: ClockPlace,
}

/// Unbroken steps of one run.
struct Piece {
    /// The run, as a place in [Layout::runs].
    run: usize,
    steps: Range<u64>,
    /// The tick of the first on the session's clock.
    tick: i64,
}

/// Where the steps of an export stand.
struct Layout {
    track: TrackId,
    label: String,
    runs: Vec<Run>,
    pieces: Vec<Piece>,
    span: Option<TickSpan>,
    places: usize,
    stored: Stored,
}

/// All of the spectrogram `track` as the contract names it, read without its levels.
///
/// # Errors
///
/// The sentence that says why the track is not exported as a spectrogram.
pub(crate) fn head(captures: &Captures, track: TrackId) -> Result<TrackOwned, &'static str> {
    let nobody = Origin::default();
    match lay(captures, track, None) {
        Ok(layout) => layout.track_of(captures, &nobody).map_err(|_error| "The spectrogram did not read."),
        Err(OpenError::NotSeries) => Err(NO_GRID),
        Err(OpenError::Refused(ExportRefused::TooShort { .. })) => Err("Nothing of it is computed yet."),
        Err(OpenError::Refused(ExportRefused::MixedRates)) => Err("Its runs have different frequencies: take a span of one."),
        Err(OpenError::Refused(ExportRefused::Unfit)) => {
            Err("It has too many frequencies for an export. Take a smaller FFT size in its lane's menu.")
        }
        Err(_) => Err("The spectrogram did not read."),
    }
}

/// Whether `asked` can be read, as far as that is known without reading the levels.
pub(crate) fn check(captures: &Captures, asked: &SpectrogramExport) -> Result<(), OpenError> {
    lay(captures, asked.track.track, about::span(asked.span)?).map(drop)
}

/// The levels `asked` names in `captures`, which come from `origin`.
pub(crate) fn open(captures: &Captures, asked: &SpectrogramExport, origin: &Origin) -> Result<Opened, OpenError> {
    let layout = lay(captures, asked.track.track, about::span(asked.span)?)?;
    let track = layout.track_of(captures, origin)?;
    let title = track.name.clone();
    let source = SpectrogramSource { track, layout, piece: 0, done: 0, read: Read::default() };
    Ok(Opened::of(title, Box::new(source)))
}

impl Run {
    /// What run `id` holds of `track`.
    fn open(captures: &Captures, id: RunId, track: TrackId) -> Result<Self, OpenError> {
        let place = captures.place_of(id).map_err(OpenError::Lane)?.ok_or(OpenError::NotSeries)?;
        // TODO(FILE-38): S7 writes levels of other steps
        let place = place.at.of_nanoseconds("an export").map_err(|steps| OpenError::Lane(steps.into()))?;
        let held = captures.store().read_run(id).map_err(OpenError::Store)?;
        let index = held.chain_of(track).grid_index(track).map_err(OpenError::Store)?;
        Ok(Self { id, held, index, place })
    }

    /// The tick of step `step` on the session's clock.
    fn tick(&self, step: u64) -> Option<i64> {
        self.index.tick_of(step).map(|tick| self.place.to_session(Tick(tick)).0)
    }

    /// The unbroken steps that start in `part` of the session's clock, added to `pieces` as run `run`.
    fn pieces_in(&self, run: usize, part: TickSpan, pieces: &mut Vec<Piece>) -> Result<(), OpenError> {
        for stretch in self.index.stretches() {
            let all = stretch.first_item..stretch.first_item.saturating_add(stretch.count);
            let from = self.first_at(all.clone(), part.start().0);
            let to = self.first_at(all, part.end().0);
            if from >= to {
                continue;
            }
            if pieces.len() >= PIECES_MAX {
                return Err(OpenError::Refused(ExportRefused::Unfit));
            }
            let tick = self.tick(from).ok_or(OpenError::NotSeries)?;
            pieces.push(Piece { run, steps: from..to, tick });
        }
        Ok(())
    }

    /// The first of `steps` that starts at or after `tick`; their end where none does.
    fn first_at(&self, steps: Range<u64>, tick: i64) -> u64 {
        let (mut low, mut high) = (steps.start, steps.end);
        while low < high {
            let middle = low + (high - low) / 2;
            if self.tick(middle).is_some_and(|at| at < tick) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }
}

/// The type the levels of `shape` are stored in; `None` for one no spectrogram has.
fn stored_of(shape: &GridShape) -> Option<Stored> {
    match shape.shape.element.scalar() {
        Scalar::I16 => Some(Stored::I16),
        Scalar::F32 => Some(Stored::F32),
        _ => None,
    }
}

/// The steps of `track` over `span`.
fn lay(captures: &Captures, track: TrackId, span: Option<TickSpan>) -> Result<Layout, OpenError> {
    let def = crate::lane::lane_def(captures, track).map_err(OpenError::Lane)?;
    let def = def.filter(is_spectrogram).ok_or(OpenError::NotSeries)?;
    let (runs, pieces) = held(captures, track, span)?;
    let shape = shape_of(&runs, &pieces)?;
    let stored = stored_of(shape).ok_or(OpenError::NotSeries)?;
    let axis = shape.axes.first().ok_or(OpenError::NotSeries)?;
    let places = usize::try_from(axis.extent.0).ok().filter(|places| *places > 0).ok_or(OpenError::NotSeries)?;
    let values_max = STEP_BYTES_MAX / if matches!(stored, Stored::I16) { 2 } else { 4 };
    if places > values_max {
        return Err(OpenError::Refused(ExportRefused::Unfit));
    }
    let label = about::name(captures, track, &def);
    Ok(Layout { track, label, runs, pieces, span, places, stored })
}

/// The runs that show `track` over `span`, and their unbroken steps in order of time.
fn held(captures: &Captures, track: TrackId, span: Option<TickSpan>) -> Result<(Vec<Run>, Vec<Piece>), OpenError> {
    let everything = TickSpan::new(EVERYTHING.0, EVERYTHING.1).ok_or(OpenError::NotSeries)?;
    let (mut runs, mut pieces) = (Vec::<Run>::new(), Vec::new());
    for (id, part) in sw_jobs::series::shown_over(captures, track, span.unwrap_or(everything)).map_err(OpenError::Store)? {
        let at = runs.iter().position(|run| run.id == id).unwrap_or(runs.len());
        if at == runs.len() {
            runs.push(Run::open(captures, id, track)?);
        }
        runs.get(at).ok_or(OpenError::NotSeries)?.pieces_in(at, part, &mut pieces)?;
    }
    pieces.sort_by_key(|piece| piece.tick);
    Ok((runs, pieces))
}

/// The one shape of the grids that give `pieces`: a file has one axis of frequencies.
fn shape_of<'r>(runs: &'r [Run], pieces: &[Piece]) -> Result<&'r GridShape, OpenError> {
    let used = |at: usize| pieces.iter().any(|piece| piece.run == at);
    let mut shapes = runs.iter().enumerate().filter(|(at, _)| used(*at)).map(|(_, run)| run.index.shape());
    let shape = shapes.next().ok_or(OpenError::Refused(ExportRefused::TooShort { min: Count::new(1) }))?;
    if shapes.any(|other| (&other.axes, other.scale, other.shape) != (&shape.axes, shape.scale, shape.shape)) {
        return Err(OpenError::Refused(ExportRefused::MixedRates));
    }
    Ok(shape)
}

impl Layout {
    /// The first run that gives steps.
    fn run(&self) -> Result<&Run, OpenError> {
        self.pieces.first().and_then(|piece| self.runs.get(piece.run)).ok_or(OpenError::NotSeries)
    }

    /// The axis of frequencies.
    fn axis(&self) -> Result<AxisOwned, OpenError> {
        let axis = self.run()?.index.shape().axes.first().ok_or(OpenError::NotSeries)?;
        let AxisCoordsOwned::Regular { origin, step } = axis.coords else {
            return Err(OpenError::NotSeries);
        };
        let exact = || {
            let (num, den) = axis.scale.to_ratio()?;
            let num = i64::try_from(num).ok()?;
            Some((origin.checked_mul(num)?, step.checked_mul(num)?, u64::try_from(den).ok()?))
        };
        let (first, step, den) = exact().ok_or(OpenError::NotSeries)?;
        Ok(AxisOwned {
            name: "Frequency".to_owned(),
            unit: axis.unit.as_ref().map(eventfull_field::unit_symbol).unwrap_or_default(),
            description: "The middle of the bin.".to_owned(),
            places: axis.extent.0,
            first,
            step,
            den,
        })
    }

    /// What a level is.
    fn cell(&self) -> Result<ChannelOwned, OpenError> {
        let shape = self.run()?.index.shape();
        let scale = || {
            let (num, den) = shape.scale.to_ratio().filter(|ratio| *ratio != (1, 1))?;
            Some(Scale {
                factor_num: i64::try_from(num).ok()?,
                factor_den: u64::try_from(den).ok()?,
                offset_num: 0,
                offset_den: 1,
            })
        };
        let is_level = matches!(self.stored, Stored::I16);
        let (name, unit, about) = if is_level {
            let about = "The power of the bin, in decibels at full scale. The lowest level stands for silence too.";
            ("Level", crate::spectrum::DBFS, about)
        } else {
            ("Power", "", "The power of the bin, 1 at a mean square of full scale.")
        };
        Ok(ChannelOwned {
            name: name.to_owned(),
            unit: unit.to_owned(),
            description: about.to_owned(),
            scale: scale(),
        })
    }

    /// The track, which comes from `origin`.
    fn track_of(&self, captures: &Captures, origin: &Origin) -> Result<TrackOwned, OpenError> {
        let steps = self.pieces.iter().map(|piece| piece.steps.end - piece.steps.start).sum();
        let mut facts = about::facts(core::slice::from_ref(&self.label), self.span, origin);
        facts.extend(self.computed(captures)?);
        Ok(TrackOwned {
            name: self.label.clone(),
            source: origin.file.clone().unwrap_or_default(),
            clock: about::clock(captures),
            facts,
            shape: ShapeOwned::Grid {
                cell: self.cell()?,
                stored: self.stored,
                axis: self.axis()?,
                steps: Some(steps),
            },
        })
    }

    /// What it was computed from and with.
    fn computed(&self, captures: &Captures) -> Result<Vec<FactOwned>, OpenError> {
        let Some((input, settings)) = sw_jobs::spectrogram_computed(captures.store(), self.run()?.id) else {
            return Ok(Vec::new());
        };
        let samples = |name: &str, count: u32| FactOwned {
            unit: "samples".to_owned(),
            ..fact(name, ScalarOwned::Int(count.into()))
        };
        let step = settings.fft.get().saturating_sub(settings.overlap.get());
        Ok(vec![
            text("Computed from", &about::named(captures, input.run, input.track).0),
            fact("Channel", ScalarOwned::Int(i128::from(settings.channel) + 1)),
            samples("FFT size", settings.fft.get()),
            text("Window", crate::spectrum::window_name(settings.window)),
            samples("Step", step),
        ])
    }
}

/// Whole steps read from the store and not all given yet.
#[derive(Default)]
struct Read {
    times: Vec<Tick>,
    values: Option<ValuesOwned>,
    /// Steps of it given.
    given: usize,
}

/// A span of a spectrogram, given some steps at a time.
struct SpectrogramSource {
    track: TrackOwned,
    layout: Layout,
    /// The piece read next.
    piece: usize,
    /// Its steps read.
    done: u64,
    read: Read,
}

impl Layout {
    /// The steps `steps` of run `run`, whole.
    fn read(&self, run: usize, steps: Range<u64>) -> Result<Read, SourceError> {
        let run = self.runs.get(run).ok_or("steps of a run that is not held")?;
        let times: Option<Vec<Tick>> = steps.clone().map(|step| run.tick(step).map(Tick)).collect();
        let times = times.ok_or("a step without a time")?;
        let values = if matches!(self.stored, Stored::I16) {
            ValuesOwned::I16(self.levels(run, &steps)?)
        } else {
            ValuesOwned::F32(self.levels(run, &steps)?)
        };
        Ok(Read { times, values: Some(values), given: 0 })
    }

    /// The levels of `steps` of `run`, step after step.
    fn levels<T: GridValue + Default>(&self, run: &Run, steps: &Range<u64>) -> Result<Vec<T>, SourceError> {
        let count = usize::try_from(steps.end.saturating_sub(steps.start))?;
        let mut levels = vec![T::default(); count.saturating_mul(self.places)];
        let mut filled = 0_usize;
        let tick = |step: u64| run.index.tick_of(step).ok_or("a step without a time");
        let time = tick(steps.start)?..tick(steps.end.saturating_sub(1))?.saturating_add(1);
        let whole = 0..u32::try_from(self.places)?;
        let reader = run.held.chain_of(self.track);
        reader.grid_cells::<T>(&run.index, time, core::slice::from_ref(&whole), 0, |tile| {
            let (GridValues::Cells(values), Some(places)) = (tile.values, tile.cells.first()) else {
                return;
            };
            let (from, width) = (places.start as usize, places.len());
            for (step, row) in (tile.first_item..).zip(values.chunks_exact(width.max(1))) {
                let Some(at) = step.checked_sub(steps.start).and_then(|at| usize::try_from(at).ok()).filter(|at| *at < count) else {
                    continue;
                };
                let start = at * self.places + from;
                if let Some(to) = levels.get_mut(start..start + width) {
                    to.copy_from_slice(row);
                    filled += width;
                }
            }
        })?;
        if filled == levels.len() {
            Ok(levels)
        } else {
            Err("levels of the spectrogram do not read: the file is damaged or they were pruned".into())
        }
    }
}

/// Steps `steps` of `values`, `places` levels each.
fn part_of(values: &ValuesOwned, steps: Range<usize>, places: usize) -> Option<ValuesOwned> {
    let range = steps.start * places..steps.end * places;
    match values {
        ValuesOwned::I16(values) => values.get(range).map(|part| ValuesOwned::I16(part.to_vec())),
        ValuesOwned::F32(values) => values.get(range).map(|part| ValuesOwned::F32(part.to_vec())),
        _ => None,
    }
}

impl Source for SpectrogramSource {
    fn track(&self) -> &TrackOwned {
        &self.track
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        let places = self.layout.places;
        if self.read.given >= self.read.times.len() {
            let Some(piece) = self.layout.pieces.get(self.piece) else {
                return Ok(None);
            };
            let from = piece.steps.start.saturating_add(self.done);
            let most = (VALUES_A_READ_MAX / places).max(1) as u64;
            let to = piece.steps.end.min(from.saturating_add(most));
            self.read = self.layout.read(piece.run, from..to)?;
            self.done = to - piece.steps.start;
            if to >= piece.steps.end {
                (self.piece, self.done) = (self.piece + 1, 0);
            }
        }
        let from = self.read.given;
        let to = self.read.times.len().min(from + (VALUES_A_BLOCK_MAX / places).max(1));
        let values = self.read.values.as_ref().and_then(|values| part_of(values, from..to, places));
        let ticks = self.read.times.get(from..to).unwrap_or_default().iter().map(|time| time.0).collect();
        self.read.given = to;
        let values = values.ok_or("levels that are not whole steps")?;
        Ok(Some(DataOwned::Grid(GridStepsOwned { ticks, values })))
    }
}
