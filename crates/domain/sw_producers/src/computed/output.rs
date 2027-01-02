//! The series a computed operator writes: one of 64-bit floats, with a gap wherever no channel has a value.

use super::maths::Maths;
use super::{Error, SettingsOwned, label};
use eventfull_core::eventfull_time::Clock;
use eventfull_core::{ClockSpan, InputReadOwned, RunId, Tick, TrackId, TrackIdentityOwned, TrackReadOwned};
use eventfull_follow::RecordError;
use eventfull_series_op::Source;
use eventfull_store::describe::derived_dimensions;
use eventfull_store::{CloseAs, RunClosed, RunOptions, SeriesChain, SeriesWriter, Store, StoreWriter};
use wire_weaver::shrink_wrap::prelude::UNib32;
use ww_si::Magnitude;
use ww_tape::summary::{SeriesStats, SeriesSummarySpec};
use ww_tape::{
    ClockNum, DimensionOwned, Element, ElementDesc, GridDefOwned, ItemNum, ItemsOwned, SeriesGrid, TrackDefOwned, TrackKey, TrackKindOwned,
    TrackNum, TrackRepeat, TypeRefOwned,
};

/// The key of the identity of a computed series, its dimensions those derived of the first input's and the operator's.
const TRACK_KEY: u64 = 0x0c0a_7ed5;
/// A summary node at level 0 holds 2^this samples.
const BASE_SHIFT: u8 = 6;

/// Samples of the first input with where they lie, and the second's values there.
#[derive(Debug, Default)]
pub(super) struct Batch {
    /// The number of each sample in the input.
    pub(super) items: Vec<ItemNum>,
    /// The tick of each.
    pub(super) ticks: Vec<Tick>,
    /// The first input's values, every channel of a sample, sample after sample.
    pub(super) first: Vec<f64>,
    /// The second's, the same way; empty for an operator of one track.
    pub(super) second: Vec<f64>,
}

impl Batch {
    pub(super) fn clear(&mut self) {
        self.items.clear();
        self.ticks.clear();
        self.first.clear();
        self.second.clear();
    }
}

/// The result being written.
pub(super) struct Output {
    run: StoreWriter,
    series: SeriesWriter,
    clock: Clock,
    maths: Maths,
    /// Every channel of the sample at hand.
    sample: Vec<f64>,
    /// Samples made and not handed to the writer.
    made: Vec<f64>,
    /// The grid of the input sample read last, and the sample after it.
    after: Option<(SeriesGrid, u64)>,
    /// Whether the next sample starts a stretch: nothing came before, or a gap.
    starts: bool,
    written: u64,
}

impl Output {
    /// Begins the result of `settings` over `first` and `second`, each of a run, as a run of `store` written with
    /// `options`, its values in `unit`.
    pub(super) fn begin(
        store: &Store,
        ((first_run, first), second): ((RunId, &Source), Option<(RunId, &Source)>),
        (settings, unit): (&SettingsOwned, Option<TypeRefOwned>),
        mut options: RunOptions,
        maths: Maths,
    ) -> Result<Self, Error> {
        let range = settings.span.map(|span| ClockSpan { clock: first.clock.key(), span });
        // this repository's commit is not known to a crate of it
        let krate = eventfull_follow::producer_crate!(crate, "");
        let record = eventfull_follow::record(super::PRODUCER, &krate, settings, (first_run, &first.def), range, &mut options);
        let mut record = record.map_err(Error::Record)?;
        if let Some((run, source)) = second {
            let dims = source.def.dimensions.iter().map(|d| (d.name.clone(), d.value.clone()));
            let identity = TrackIdentityOwned::new(source.def.key.0, dims).ok_or(Error::Record(RecordError::Dimensions))?;
            let read = TrackReadOwned { identity, range };
            match record.inputs.iter_mut().find(|input| input.run == run) {
                Some(input) => input.tracks.push(read),
                None => record.inputs.push(InputReadOwned { run, tracks: vec![read], last_close: None }),
            }
        }
        let mut run = store.begin_run(&record, options)?;
        let number = run.add_clock(&first.clock)?;
        let channels = first.channels.max(second.map_or(1, |(_, source)| source.channels));
        let def = def((first, channels), number, (settings, unit));
        // the first sample's tick is learnt with it: a restart before the first sample names it
        let series = run.add_series_track(&def, Tick(0), None, SeriesChain::Shared)?;
        Ok(Self {
            run,
            series,
            clock: first.clock.clone(),
            maths,
            sample: vec![f64::NAN; usize::try_from(channels).unwrap_or(usize::MAX)],
            made: Vec::new(),
            after: None,
            starts: true,
            written: 0,
        })
    }

    pub(super) fn run(&self) -> RunId {
        self.run.id()
    }

    pub(super) fn track(&self) -> TrackId {
        self.series.id()
    }

    pub(super) const fn written(&self) -> u64 {
        self.written
    }

    /// Writes what the samples of `batch` make, all on `grid` of the first input.
    pub(super) fn write(&mut self, batch: &Batch, grid: SeriesGrid) -> Result<(), Error> {
        let samples = batch.items.len().max(1);
        let (firsts, seconds) = (batch.first.len() / samples, batch.second.len() / samples);
        let of = |values: &[f64], width: usize, at: usize| at * width..(at * width + width).min(values.len());
        for (at, (&item, &tick)) in batch.items.iter().zip(&batch.ticks).enumerate() {
            if !self.after.is_some_and(|(last, next)| next == item.get() && last.same_grid(&grid)) {
                self.maths.restart();
                self.starts = true;
            }
            self.after = Some((grid, item.get().saturating_add(1)));
            let first = batch.first.get(of(&batch.first, firsts, at)).unwrap_or_default();
            let second = batch.second.get(of(&batch.second, seconds, at)).unwrap_or_default();
            if !self.maths.sample(first, second, &mut self.sample) {
                self.starts = true;
                continue;
            }
            if self.starts {
                self.hand_over()?;
                self.series.restart(tick, Magnitude::ONE)?;
                self.starts = false;
            }
            self.made.extend_from_slice(&self.sample);
            self.written = self.written.saturating_add(1);
        }
        self.hand_over()?;
        // complete up to the last sample read, one that made none too
        if let Some(edge) = batch.ticks.last() {
            self.run.cover_to(&self.clock, *edge);
        }
        Ok(())
    }

    /// Hands the samples made to the writer.
    fn hand_over(&mut self) -> Result<(), Error> {
        if !self.made.is_empty() {
            self.series.push_samples(&self.made)?;
            self.made.clear();
        }
        Ok(())
    }

    /// Seals what is written and closes the run.
    pub(super) fn finish(mut self) -> Result<RunClosed, Error> {
        self.series.seal()?;
        drop(self.series);
        Ok(self.run.close(CloseAs::Closed)?)
    }
}

/// The definition of the result of `settings` over `first`, of `channels` channels in `unit`, on clock `number` of its
/// run.
fn def((first, channels): (&Source, u32), number: u32, (settings, unit): (&SettingsOwned, Option<TypeRefOwned>)) -> TrackDefOwned {
    let element = ElementDesc::of(Element::F64);
    let mut dimensions = derived_dimensions(&first.def, "operator", settings.instance);
    dimensions.push(DimensionOwned { name: "op".to_owned(), value: settings.op.name().to_owned() });
    dimensions.sort_by(|a, b| a.name.cmp(&b.name));
    TrackDefOwned {
        number: TrackNum::new(1),
        key: TrackKey(TRACK_KEY),
        clock: ClockNum::new(number),
        dimensions,
        items: ItemsOwned::Numbers { element, unit },
        label: label(settings, &first.def.label),
        repeat: TrackRepeat::Stream,
        kind: TrackKindOwned::Series(GridDefOwned {
            channels: UNib32(channels),
            period: first.period,
            scale: Magnitude::ONE,
            summaries: Some(SeriesSummarySpec {
                base_shift: BASE_SHIFT,
                stats: SeriesStats::all(element),
                clip: None,
            }),
            media: None,
            axes: Vec::new(),
        }),
        owner: [0; 32],
        relations: Vec::new(),
        defined_twice: false,
    }
}
