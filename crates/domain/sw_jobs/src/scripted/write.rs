//! The tracks an analysis script made, written into one run of the store.
//!
//! A run holds the whole result of one evaluation of the script and is closed when it is written. Its record names the
//! input and the [Settings], so an opened project finds the result and what made it.
//!
//! The values of a series track lie on grids of time. The smallest distance of two values is the period: values at an
//! even pace make one grid, and each other value begins a grid of its own. A script makes at most
//! [sw_script::analysis::MADE_MAX] values, so a track lies on no more grids than that.

use core::ops::ControlFlow;
use eventfull_core::ClockSpan;
use eventfull_time::Clock;
use sw_analyses_api::{ResultLane, SCRIPT_TRACKS_MAX};
use sw_api_types::{RunId, SessionTime, TrackId, TrackRef};
use sw_capture::eventfull_store::describe::{derived_dimensions, track_def_id};
use sw_capture::eventfull_store::{Aborted, CloseAs, RunOptions, SeriesChain, SeriesWriter, Store, StoreError, StoreWriter};
use sw_capture::{Captures, ClockPlace, Tick, TickSpan};
use sw_items::script::{SCRIPT_ITEM_PATH, ScriptItemOwned};
use sw_script::analysis::Spread;
use sw_script::{MadeData, MadeTrack};
use sw_script_api::{ScriptId, ScriptRevision};
use sw_session::AddedFull;
use sw_session_clock::OtherSteps;
use wire_weaver::shrink_wrap::{DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned};
use ww_api::prelude::*;
use ww_si::exact_units::Ratio64;
use ww_si::units::Item;
use ww_si::{Count, Nanos, Permille};
use ww_tape::summary::{SeriesStats, SeriesSummarySpec};
use ww_tape::{
    ClockNum, DimensionOwned, Element, ElementDesc, Ends, EventsDef, GridDefOwned, ItemsOwned, Magnitude, TrackDefOwned, TrackKey,
    TrackKindOwned, TrackNum, TrackRepeat, TypeRefOwned,
};

use super::{PRODUCER, spread};
use crate::analysis::discard;
use crate::record::{result_record, this_crate};

/// The key of the identity of a script's tracks: its dimensions are the input's, the lane and the place in the script.
const TRACK_KEY: u64 = 0x5c21_97a5;
/// The dimension that says which of the script's tracks one is.
const INDEX: &str = "script.track";
/// The dimension that tells a track of values from one of items at the same place.
pub(super) const HOLDS: &str = "script.holds";
/// Longest label of a track, in bytes.
pub(super) const LABEL_MAX: usize = 128;
/// The period of a series of one value or none.
const PERIOD_ALONE: Nanos<i64> = Nanos::new(1_000_000);
/// How far off its place on the grid a value may lie, of the period.
const PLACE_OFF_MAX: Permille<i64> = Permille::new(1);
/// The [Permille] of a whole.
const WHOLE: Permille<i64> = Permille::new(1000);
/// Values handed to the store at once.
const BATCH: usize = 1 << 14;
/// A summary node at level 0 holds 2^this values.
const BASE_SHIFT: u8 = 6;

/// What made a result, as its run's record and the project's recipe keep it.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct Settings<'i> {
    /// The script.
    pub script: ScriptId,
    /// The revision of its text; 0 for a lane nothing is made on yet.
    pub revision: ScriptRevision,
    /// The values of its settings, an object of JSON; empty: its own.
    pub settings: &'i str,
    /// Which result lane over the input's track it is on.
    pub lane: ResultLane,
    /// The ticks of the input's clock it reads alone.
    pub span: Option<TickSpan>,
}

/// `settings` of a result as one nothing is made on yet has them; `None` for bytes this version cannot read.
pub(crate) fn without_revision(settings: &[u8]) -> Option<Vec<u8>> {
    let read = SettingsOwned::from_ww_bytes_owned(settings).ok()?;
    SettingsOwned { revision: ScriptRevision(0), ..read }.to_ww_bytes_owned().ok()
}

/// Why a result was not written.
#[derive(Debug)]
pub(super) enum Unwritten {
    /// The store refused it.
    Store(StoreError),
    /// The input is not described as a series on a clock.
    NoInput,
    /// The input's clock counts in other steps than nanoseconds.
    Steps(OtherSteps),
    /// A definition or an item does not fit its bytes.
    Encode(wire_weaver::shrink_wrap::Error),
    /// Scripts and agents added what they may to the session.
    Full(AddedFull),
    /// The job was asked to stop.
    Stopped,
}

impl core::fmt::Display for Unwritten {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Store(error) => write!(f, "the result was not written: {error}"),
            Self::NoInput => f.write_str("the input's run does not describe it"),
            Self::Steps(error) => error.fmt(f),
            Self::Encode(error) => write!(f, "the result does not fit its form: {error:?}"),
            Self::Full(full) => write!(f, "the result was not written: {full}"),
            Self::Stopped => f.write_str("stopped"),
        }
    }
}

impl core::error::Error for Unwritten {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            Self::Full(full) => Some(full),
            _ => None,
        }
    }
}

impl From<StoreError> for Unwritten {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<wire_weaver::shrink_wrap::Error> for Unwritten {
    fn from(error: wire_weaver::shrink_wrap::Error) -> Self {
        Self::Encode(error)
    }
}

/// What a result is written of and where it shows.
pub(super) struct Target<'t> {
    pub(super) captures: &'t Captures,
    pub(super) input: TrackRef,
    /// Where it shows; `None`, all of the timeline.
    pub(super) range: Option<ClockSpan>,
    pub(super) settings: &'t SettingsOwned,
}

/// A result written to a run of its own, closed.
#[derive(Debug)]
pub(super) struct Written {
    /// The tracks, in the order the script made them; never empty.
    pub(super) tracks: Vec<TrackRef>,
    /// The values and items on all of them.
    pub(super) items: Count<Item, u64>,
}

impl Written {
    /// The run and its first track.
    pub(super) fn output(&self) -> TrackRef {
        *self.tracks.first().expect("write makes at least one track")
    }

    /// Shows it over `ranges`, a `None` one all of the timeline.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store refuses a put.
    pub(super) fn show(&self, store: &Store, ranges: &[Option<ClockSpan>]) -> Result<(), StoreError> {
        let ids: Vec<TrackId> = self.tracks.iter().map(|track| track.track).collect();
        for range in ranges {
            // the run holds its puts: dropping it takes them back
            let _put = store.put(self.output().run, &ids, *range, Aborted::Refuse)?;
        }
        Ok(())
    }
}

/// Where the clock of the input sits on the session's.
fn place_of(target: &Target<'_>) -> Result<ClockPlace, Unwritten> {
    let place = target.captures.place_of(target.input.run).ok().flatten().ok_or(Unwritten::NoInput)?;
    // TODO(FILE-38): S7 computes over other steps
    place.at.of_nanoseconds("a script").map_err(Unwritten::Steps)
}

/// Writes `made`, at least one track, as a run of `target` with `options`, and closes it; `stop` is asked between
/// batches. It does not show yet. A result not written whole leaves no run.
///
/// # Errors
///
/// [Unwritten].
pub(super) fn write(target: &Target<'_>, options: RunOptions, made: Vec<MadeTrack>, stop: &dyn Fn() -> bool) -> Result<Written, Unwritten> {
    let store = target.captures.store();
    let described = store.described(target.input.run)?;
    let input = described.track_by_id(target.input.track).ok_or(Unwritten::NoInput)?;
    let clock = described.clocks.get(&input.clock.get()).ok_or(Unwritten::NoInput)?;
    let place = place_of(target)?;
    let settings = target.settings.to_ww_bytes_owned()?;
    let record = result_record(PRODUCER, (target.input.run, input, target.range), settings).ok_or(Unwritten::NoInput)?;
    let writer = store.begin_run(&record, options)?;
    let run = writer.id();
    let mut on = Writing { writer, clock, input, lane: target.settings.lane, place, stop };
    match on.all(made) {
        Ok((tracks, items)) => Ok(Written {
            tracks: tracks.into_iter().map(|track| TrackRef { run, track }).collect(),
            items: Count::new(items),
        }),
        Err(error) => {
            // closed first: a run still written is not dropped
            if let Err(close) = on.writer.close(CloseAs::Aborted { why: "the result was not written whole" }) {
                logweaver_marks::warn!(
                    name: "script.not_closed",
                    "a script's result did not close: {error}",
                    error: str = logweaver_marks::Text::format(format_args!("{close}")).as_str()
                );
            }
            drop(on);
            discard(target.captures, run);
            Err(error)
        }
    }
}

/// A result's run while it is written.
struct Writing<'w> {
    writer: StoreWriter,
    clock: &'w Clock,
    input: &'w TrackDefOwned,
    lane: ResultLane,
    /// Where the clock sits on the session's.
    place: ClockPlace,
    stop: &'w dyn Fn() -> bool,
}

impl Writing<'_> {
    /// Writes every track of `made` and closes the run: the tracks, and how many values and items they hold.
    fn all(&mut self, made: Vec<MadeTrack>) -> Result<(Vec<TrackId>, u64), Unwritten> {
        let clock = self.writer.add_clock(self.clock)?;
        let mut tracks = Vec::with_capacity(made.len());
        let mut items = 0_u64;
        for (at, track) in made.into_iter().enumerate() {
            let number = self.writer.next_track_number()?;
            let mut def = self.def((number, clock), at, &track);
            items = items.saturating_add(match track.data {
                MadeData::Series { points, spread, .. } => self.means(&mut def, points, &spread)?,
                MadeData::Items(all) => self.items(&def, all)?,
            });
            tracks.push(track_def_id(&def));
        }
        self.writer.close(CloseAs::Closed)?;
        Ok((tracks, items))
    }

    /// Writes `points` as the series `def` defines, and behind them how far off those may be that `spread` tells it of: how
    /// many points.
    fn means(&mut self, def: &mut TrackDefOwned, points: Vec<(SessionTime, f64)>, spread: &[Spread]) -> Result<u64, Unwritten> {
        let deviations = spread::beside(&points, spread);
        let count = self.series(def, points)?;
        if let Some(deviations) = deviations {
            let number = self.writer.next_track_number()?;
            self.series(&mut spread::def(def, number, self.writer.id()), deviations)?;
        }
        Ok(count)
    }

    /// The definition of `track`, the script's track `at`, as track `number` on `clock` of the run.
    fn def(&self, (number, clock): (u32, u32), at: usize, track: &MadeTrack) -> TrackDefOwned {
        let element = ElementDesc::of(Element::F64);
        let (holds, items, kind) = match &track.data {
            MadeData::Series { unit, .. } => {
                let unit = (!unit.is_empty()).then(|| unit_of(unit));
                let grid = GridDefOwned {
                    channels: UNib32(1),
                    period: whole_ns(PERIOD_ALONE),
                    scale: Magnitude::ONE,
                    summaries: Some(SeriesSummarySpec {
                        base_shift: BASE_SHIFT,
                        stats: SeriesStats::all(element),
                        clip: None,
                    }),
                    media: None,
                    axes: Vec::new(),
                };
                ("values", ItemsOwned::Numbers { element, unit }, TrackKindOwned::Series(grid))
            }
            MadeData::Items(_) => (
                "items",
                ItemsOwned::ShrinkWrap(sw_items::type_ref_owned(SCRIPT_ITEM_PATH)),
                TrackKindOwned::Events(EventsDef { ends: Ends::Spans, flags: false }),
            ),
        };
        let mut dimensions = derived_dimensions(self.input, PRODUCER, self.lane.0);
        // as wide as the last of 32, so the lanes sort in the script's order
        dimensions.push(DimensionOwned { name: INDEX.to_owned(), value: format!("{at:02}") });
        dimensions.push(DimensionOwned { name: HOLDS.to_owned(), value: holds.to_owned() });
        dimensions.sort_by(|a, b| a.name.cmp(&b.name));
        TrackDefOwned {
            number: TrackNum::new(number),
            key: TrackKey(TRACK_KEY),
            clock: ClockNum::new(clock),
            dimensions,
            items,
            label: crate::work::bounded::<LABEL_MAX>(&track.name).to_string(),
            repeat: TrackRepeat::Stream,
            kind,
            owner: [0; 32],
            relations: Vec::new(),
            defined_twice: false,
        }
    }

    /// The tick of session time `at`.
    fn tick(&self, at: SessionTime) -> i64 {
        self.place.search_floor(Tick(at.raw())).0
    }

    /// Writes `points` as the series `def` defines, its period set to their smallest distance: how many.
    fn series(&mut self, def: &mut TrackDefOwned, points: Vec<(SessionTime, f64)>) -> Result<u64, Unwritten> {
        let points = in_order(points.into_iter().map(|(at, value)| (self.tick(at), value)).collect());
        let (period, grids) = even(&points).map_or_else(
            || {
                let period = smallest_distance(&points);
                (whole_ns(period), grids(&points, period))
            },
            |period| (period, core::iter::once(0..points.len()).collect()),
        );
        if let TrackKindOwned::Series(grid) = &mut def.kind {
            grid.period = period;
        }
        // the first value's tick is learnt with it: a restart before it names it
        let mut series = self.writer.add_series_track(def, Tick(0), None, SeriesChain::Shared)?;
        for grid in grids {
            let on = points.get(grid).unwrap_or_default();
            if self.grid(&mut series, on)?.is_break() {
                return Err(Unwritten::Stopped);
            }
        }
        series.seal()?;
        Ok(points.len() as u64)
    }

    /// Writes `points`, all on one grid that begins at the first; breaks when asked to stop.
    fn grid(&self, series: &mut SeriesWriter, points: &[(i64, f64)]) -> Result<ControlFlow<()>, Unwritten> {
        let Some((first, _)) = points.first() else {
            return Ok(ControlFlow::Continue(()));
        };
        series.restart(Tick(*first), Magnitude::ONE)?;
        for batch in points.chunks(BATCH) {
            if (self.stop)() {
                return Ok(ControlFlow::Break(()));
            }
            let values: Vec<f64> = batch.iter().map(|(_, value)| *value).collect();
            series.push_samples(&values)?;
        }
        Ok(ControlFlow::Continue(()))
    }

    /// Writes `items` as the events `def` defines, in order of their start: how many.
    fn items(&mut self, def: &TrackDefOwned, mut items: Vec<((SessionTime, SessionTime), ScriptItemOwned)>) -> Result<u64, Unwritten> {
        items.sort_by_key(|((start, _), _)| start.raw());
        let mut events = self.writer.add_events_track(def)?;
        for batch in items.chunks(BATCH) {
            if (self.stop)() {
                return Err(Unwritten::Stopped);
            }
            for ((start, end), item) in batch {
                let start = self.tick(*start);
                let end = self.tick(*end).max(start);
                events.push(Tick(start), Tick(end), 0, &item.to_ww_bytes_owned()?)?;
            }
        }
        events.seal()?;
        Ok(items.len() as u64)
    }
}

/// `period` as a grid of time holds it, in ns; one below a ns is a ns, the least distance of two ticks.
fn whole_ns(period: Nanos<i64>) -> Ratio64 {
    u64::try_from(period.get()).ok().and_then(Ratio64::int).unwrap_or(Ratio64::ONE)
}

/// How far off its place a value on a grid of `period` may lie, in ns.
fn off_max(period: Nanos<i64>) -> i128 {
    i128::from(period.get()) * i128::from(PLACE_OFF_MAX.get()) / i128::from(WHOLE.get())
}

/// `points` in order of their ticks, the last one of each tick.
fn in_order(mut points: Vec<(i64, f64)>) -> Vec<(i64, f64)> {
    points.sort_by_key(|(tick, _)| *tick);
    points.dedup_by(|next, kept| {
        let same = next.0 == kept.0;
        if same {
            *kept = *next;
        }
        same
    });
    points
}

/// The period of `points` where all of them lie at one pace, a fraction of a ns where it is one: the third of a
/// microsecond of a series at 3 MHz. `None` for fewer than two, or where one lies off its place.
fn even(points: &[(i64, f64)]) -> Option<Ratio64> {
    let ((first, _), (last, _)) = (points.first()?, points.last()?);
    let steps = i128::try_from(points.len()).ok()? - 1;
    let whole = i128::from(*last) - i128::from(*first);
    if steps < 1 || whole < steps {
        return None;
    }
    let off_max = off_max(Nanos::new(i64::try_from(whole / steps).unwrap_or(i64::MAX))).max(1);
    let on_its_place = |(at, (tick, _)): (i128, &(i64, f64))| {
        let place = i128::from(*first) + at * whole / steps;
        (i128::from(*tick) - place).abs() <= off_max
    };
    let all = (0..).zip(points).all(on_its_place);
    all.then(|| Ratio64::new(u64::try_from(whole).ok()?, u64::try_from(steps).ok()?)).flatten()
}

/// The smallest distance of two of `points`, which are in order and each at a tick of its own.
fn smallest_distance(points: &[(i64, f64)]) -> Nanos<i64> {
    let pairs = points.iter().zip(points.iter().skip(1));
    let distances = pairs.map(|((one, _), (next, _))| next.saturating_sub(*one));
    distances.min().map_or(PERIOD_ALONE, |least| Nanos::new(least.max(1)))
}

/// The stretches of `points` that lie on a grid of `period` each, no point further off its place than
/// [PLACE_OFF_MAX] of the period.
///
/// No two points are nearer than the period, so one that is off its place is past it, and a new grid begins more than a
/// period after the last place, as the store asks.
fn grids(points: &[(i64, f64)], period: Nanos<i64>) -> Vec<core::ops::Range<usize>> {
    let off_max = off_max(period);
    let mut grids: Vec<core::ops::Range<usize>> = Vec::new();
    let mut place = 0_i64;
    for (at, (tick, _)) in points.iter().enumerate() {
        place = place.saturating_add(period.get());
        match grids.last_mut() {
            Some(grid) if i128::from(tick.saturating_sub(place).saturating_abs()) <= off_max => grid.end = at + 1,
            _ => {
                place = *tick;
                grids.push(at..at + 1);
            }
        }
    }
    grids
}

/// The unit of symbol `symbol` as a track names it: by the symbol itself, which a script gives and no bundle defines.
fn unit_of(symbol: &str) -> TypeRefOwned {
    TypeRefOwned { path: symbol.to_owned(), ..this_crate() }
}

/// The tracks of a script's run `run` of `store`, in the script's order, and how many values and items they hold;
/// `None` for a run that does not read, and for one of more tracks than a script makes: a file can hold any.
pub(super) fn tracks_of(store: &Store, run: RunId) -> Option<(Vec<TrackRef>, u64)> {
    let described = store.described(run).ok()?;
    let ours = described.tracks.values().filter(|def| def.key == TrackKey(TRACK_KEY));
    let tracks: Vec<TrackRef> = ours.map(|def| TrackRef { run, track: track_def_id(def) }).collect();
    if tracks.len() > SCRIPT_TRACKS_MAX {
        return None;
    }
    let held = store.read_run(run).ok()?;
    let ends = tracks.iter().map(|track| held.chain_of(track.track).sealed_end(track.track));
    let items = ends.map(|end| end.map_or(0, |end| end.items)).sum();
    Some((tracks, items))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ticks: &[i64]) -> Vec<(i64, f64)> {
        ticks.iter().map(|tick| (*tick, 0.0)).collect()
    }

    #[test]
    fn a_run_of_more_tracks_than_a_script_makes_is_no_result() {
        let (captures, input) = crate::scripted::samples::tests::recorded(&[1, 2, 3]);
        let settings = SettingsOwned {
            script: ScriptId(1),
            revision: ScriptRevision(1),
            settings: String::new(),
            lane: ResultLane(0),
            span: None,
        };
        let target = Target { captures: &captures, input, range: None, settings: &settings };
        let listed = |count: usize| {
            let track = |nth: usize| MadeTrack { name: format!("t{nth}"), data: MadeData::Items(Vec::new()) };
            let nonce = count as u64 + 100;
            let made = (0..count).map(track).collect();
            let written = write(&target, captures.run_options(nonce), made, &|| false).expect("written");
            tracks_of(captures.store(), written.output().run).map(|(tracks, _)| tracks.len())
        };
        assert_eq!(listed(SCRIPT_TRACKS_MAX), Some(SCRIPT_TRACKS_MAX), "the most a script makes");
        assert_eq!(listed(SCRIPT_TRACKS_MAX + 2), None, "no script made that many");
    }

    #[test]
    fn a_long_series_at_uneven_times_is_written_whole() {
        let (captures, input) = crate::scripted::samples::tests::recorded(&[1, 2, 3]);
        let settings = SettingsOwned {
            script: ScriptId(1),
            revision: ScriptRevision(1),
            settings: String::new(),
            lane: ResultLane(0),
            span: None,
        };
        let target = Target { captures: &captures, input, range: None, settings: &settings };
        // 20 kHz, each up to 2 us late: such as the duty of each period of a PWM signal
        let late = |n: i64| (n.wrapping_mul(6_364_136_223_846_793_005) >> 33).rem_euclid(2_000);
        let points: Vec<(SessionTime, f64)> = (0..150_000_i32)
            .map(|n| (SessionTime::new(Nanos::new(i64::from(n) * 50_000 + late(i64::from(n)))), f64::from(n)))
            .collect();
        let ticks: Vec<(i64, f64)> = points.iter().map(|(at, value)| (at.raw(), *value)).collect();
        let on = grids(&ticks, smallest_distance(&ticks)).len();
        assert!(on > 100_000, "most values begin a grid of their own: {on}");
        let data = MadeData::Series { unit: "%".to_owned(), points, spread: Vec::new() };
        let made = vec![MadeTrack { name: "duty".to_owned(), data }];
        let written = write(&target, captures.run_options(9), made, &|| false).expect("a script may make 1,000,000 values");
        assert_eq!(written.items.get(), 150_000, "each is there");
        let out = written.output();
        let described = captures.store().described(out.run).expect("the run reads");
        assert_eq!(described.track_by_id(out.track).expect("its track").label, "duty", "on the script's track");
    }

    #[test]
    fn means_keep_their_deviations_beside_them() {
        let (captures, input) = crate::scripted::samples::tests::recorded(&[1, 2, 3]);
        let settings = SettingsOwned {
            script: ScriptId(1),
            revision: ScriptRevision(1),
            settings: String::new(),
            lane: ResultLane(0),
            span: None,
        };
        let target = Target { captures: &captures, input, range: None, settings: &settings };
        let second = |n: i64| SessionTime::new(Nanos::new(n * 1_000_000_000));
        let data = MadeData::Series {
            unit: "V".to_owned(),
            points: vec![(second(0), 1.5), (second(1), 2.5)],
            spread: vec![Spread { at: second(0), mean: 1.5, deviation: 0.25 }],
        };
        let made = vec![MadeTrack { name: "means".to_owned(), data }];
        let written = write(&target, captures.run_options(9), made, &|| false).expect("written");
        assert_eq!((written.tracks.len(), written.items.get()), (1, 2), "the deviations are no track of the result");
        let out = written.output();
        let (tracks, items) = tracks_of(captures.store(), out.run).expect("a result");
        assert_eq!((tracks, items), (vec![out], 2), "nor are they once it is opened again");
        let described = captures.store().described(out.run).expect("the run reads");
        let spreads = sw_reader::spreads(&described);
        let beside = spreads.get(&out.track).expect("tied to the means");
        let held = captures.store().read_run(out.run).expect("it reads");
        let end = held.chain_of(*beside).sealed_end(*beside).expect("sealed");
        assert_eq!(end.items, 2, "a value for each mean");
    }

    #[test]
    fn values_at_an_even_pace_make_one_grid() {
        let points = at(&[100, 200, 300, 400]);
        assert_eq!(smallest_distance(&points), Nanos::new(100), "their distance");
        assert_eq!(grids(&points, Nanos::new(100)), [0..4], "one grid");
    }

    #[test]
    fn a_value_off_the_grid_begins_its_own_more_than_a_period_later() {
        let points = at(&[0, 100, 250, 350, 1000]);
        let period = smallest_distance(&points);
        assert_eq!(grids(&points, period), [0..2, 2..4, 4..5], "a grid per even stretch");
    }

    #[test]
    fn rounded_times_make_one_grid_of_their_exact_pace() {
        let thirds: Vec<i64> = (0..=30_000).map(|n| n * 1000 / 3).collect();
        assert_eq!(even(&at(&thirds)), Ratio64::new(1000, 3), "3 MHz, its times in whole ns");
    }

    #[test]
    fn values_with_a_hole_are_not_even() {
        assert_eq!(even(&at(&[0, 100, 200, 400])), None, "a value is missing");
        assert_eq!(even(&at(&[7])), None, "one value has no pace");
    }

    #[test]
    fn the_last_value_of_a_tick_is_kept() {
        assert_eq!(in_order(vec![(5, 1.0), (1, 2.0), (5, 3.0)]), [(1, 2.0), (5, 3.0)], "in order, one per tick");
    }

    #[test]
    fn one_value_has_a_period() {
        assert_eq!(smallest_distance(&at(&[7])), Nanos::new(1_000_000), "a millisecond");
    }
}
