//! The charts of edges: their timing, and the bathtub that follows from it.

use crate::figure::{Figure, Lead, Moments};
use crate::place::{origin_note, placed};
use crate::protocol::{Place, noted};
use crate::timing::eye;
use crate::timing::source::{Edges, Lanes};
use crate::{ChartKind, NoChart, TimingSettings};
use eventfull_chart_inputs::ItemAt;
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use sw_api_types::TrackId;
use sw_capture::{Tick, TickSpan};
use ve_chart::Chart;
use ve_chart_kinds::Value;
use ve_chart_kinds::timing::{Bathtub, Clock, EdgeReading, EdgeTiming, Quantity, Spread, TimingError};

/// Ticks of the session's clock in a second.
const TICKS_A_SECOND: f64 = 1e9;

/// The chart of `kind` of what `lanes` have read.
pub(crate) fn draw(lanes: &Lanes, (kind, settings): (ChartKind, &TimingSettings), place: Place) -> Result<Figure, NoChart> {
    if kind == ChartKind::Eye {
        return eye::draw(lanes, settings, place);
    }
    let (track, source) = &lanes.main;
    let edges = source.edges(settings, settings.taken())?;
    if edges.times.is_empty() {
        return Err(NoChart::Empty);
    }
    let clock = settings.bit.map_or(Clock::EachPeriod, Clock::Near);
    let timing = EdgeTiming::new(edges.times.clone()).clock(clock).pause(settings.pause).show(settings.quantity);
    let (run, shift) = place;
    let origin = placed(edges.origin, shift);
    let rows = Rows { edges: &edges, track: *track, origin };
    let mut notes = Vec::new();
    let (chart, mut read, led, origin) = if kind == ChartKind::Bathtub {
        let timing = timing.read()?;
        let (chart, read) = bathtub(&timing, settings.target)?;
        notes.push("The dashed lines take the jitter as random with two bounded halves: the dual-Dirac model.".to_owned());
        (chart, read, rows.of_bathtub(&timing), None)
    } else {
        let (chart, timing) = timing.draw()?;
        notes.push(origin_note(origin));
        notes.push("The even clock is the straight line through all edges: slow wander counts as lateness.".to_owned());
        let rows = rows.of_trace(&timing, settings.quantity);
        (chart, timing_json(&timing, edges.times.len()), rows, Some(origin))
    };
    read["threshold"] = edges.level.into();
    notes.extend(edges.notes.iter().cloned());
    Ok(Figure {
        chart: noted(chart, notes),
        run: Some(run),
        origin,
        read,
        leads: led.items,
        moments: led.moments,
        rows: None,
        sweep: None,
        is_of_samples: edges.ordinals.is_empty(),
    })
}

/// The bathtub of `timing`, and what was read.
fn bathtub(timing: &EdgeReading, target: f64) -> Result<(Chart, Json), TimingError> {
    let (chart, got) = Bathtub::of(timing).target(target).draw()?;
    let margin = match &got.margin {
        Ok(margin) => json!({
            "random_rms_s": value_json(margin.random),
            "bounded_s": value_json(margin.bounded),
            "total_s": value_json(margin.total),
            "open_s": value_json(margin.open),
        }),
        Err(why) => json!({ "none": why.to_string() }),
    };
    let read = json!({
        "bit_s": value_json(timing.period),
        "edges": timing.error.count,
        "edges_a_bit": got.edges_a_bit,
        "target": got.target,
        "counted_to": got.counted_to(),
        "margin": margin,
    });
    Ok((chart, read))
}

/// What was read of the timing of so many `edges`.
fn timing_json(timing: &EdgeReading, edges: usize) -> Json {
    json!({
        "edges": edges,
        "period_s": value_json(timing.period),
        "runs": timing.runs,
        "periods_without_edge": timing.skipped,
        "error_s": spread_json(Ok(&timing.error)),
        "period_jitter_s": spread_json(timing.period_jitter.as_ref()),
        "cycle_to_cycle_s": spread_json(timing.cycle_to_cycle.as_ref()),
    })
}

/// `value` with its standard error.
pub(crate) fn value_json(value: Value) -> Json {
    json!({ "value": value.value, "error": value.error })
}

/// `spread`, or why there is none.
pub(crate) fn spread_json(spread: Result<&Spread, &TimingError>) -> Json {
    match spread {
        Ok(spread) => json!({
            "mean": value_json(spread.mean),
            "rms": value_json(spread.rms),
            "low": spread.low,
            "high": spread.high,
            "count": spread.count,
        }),
        Err(why) => json!({ "none": why.to_string() }),
    }
}

/// The stretch of session time from `from` to `to` seconds after `origin`; one tick at least.
pub(crate) fn stretch(origin: Tick, [from, to]: [f64; 2]) -> TickSpan {
    // spirit-level: allow(exact-units-in-bodies) seconds, in the plain numbers of a chart's columns
    let at = |seconds: f64| origin.0.saturating_add((seconds * TICKS_A_SECOND).round() as i64);
    let (start, end) = (at(from), at(to));
    TickSpan::new(Tick(start), Tick(end.max(start.saturating_add(1)))).unwrap_or(TickSpan::instant(Tick(start)))
}

/// Edges as the marks of a chart lead to them.
struct Rows<'e> {
    edges: &'e Edges,
    track: TrackId,
    origin: Tick,
}

/// What the marks of a chart lead to.
#[derive(Default)]
struct Led {
    items: HashMap<[usize; 2], Lead>,
    moments: HashMap<[usize; 2], Moments>,
}

impl Rows<'_> {
    /// The trace of `quantity`: each point leads to its edge, in samples to the period it ends.
    fn of_trace(&self, timing: &EdgeReading, quantity: Quantity) -> Led {
        let mut led = Led::default();
        self.lead(&mut led, [0, 1], &timing.track(quantity).edges, timing.period.value);
        led
    }

    /// The counted halves of a bathtub: the later edges at the start of the bit, the earlier ones at its end.
    fn of_bathtub(&self, timing: &EdgeReading) -> Led {
        let late = &timing.track(Quantity::Error).values;
        let mut rows: Vec<usize> = (0..late.len()).collect();
        rows.sort_by(|a, b| late[*a].total_cmp(&late[*b]));
        let half = rows.len().div_ceil(2);
        let mut led = Led::default();
        self.lead(&mut led, [0, 0], &rows[rows.len() - half..], timing.period.value);
        self.lead(&mut led, [0, 1], &rows[..half], timing.period.value);
        led
    }

    // spirit-level: allow(exact-units-quantity) seconds, in the plain numbers of a chart's columns
    /// Lets the rows of layer `at` lead to the edges `rows`.
    fn lead(&self, led: &mut Led, at: [usize; 2], rows: &[usize], period: f64) {
        if self.edges.ordinals.is_empty() {
            let times = rows.iter().filter_map(|row| self.edges.times.get(*row));
            let spans = times.map(|time| stretch(self.origin, [time - period, *time])).collect();
            led.moments.insert(at, Moments { track: self.track, spans, marks_a_span: 1 });
        } else {
            let ordinal = |row: &usize| self.edges.ordinals.get(*row).map(|ordinal| ItemAt { track: self.track, ordinal: *ordinal });
            led.items.insert(at, Lead::new(rows.iter().map(|row| ordinal(row).into_iter().collect())));
        }
    }
}
