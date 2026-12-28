//! The waterfall of a signal: its spectrum over time.

use crate::figure::{Figure, Moments};
use crate::place::{origin_note, placed};
use crate::progress::Progress;
use crate::protocol::{Place, noted};
use crate::radio::source::Lanes;
use crate::radio::spectra::{Frames, hertz, level, unit};
use crate::timing::stretch;
use crate::{ChartKind, NoChart, RadioSettings};
use serde_json::json;
use std::collections::HashMap;
use sw_capture::Tick;
use ve_chart::{AxisOf, Chart, Plane, Span, Unit};
use ve_chart_kinds::radio::Waterfall;

/// Points of a transform where none are set.
const POINTS: u32 = 1_024;
/// Most rows: more than a screen has pixels.
const ROWS_MAX: usize = 2_000;
/// Most cells it computes: 32 MB of levels.
const CELLS_MAX: usize = 1 << 22;
/// How far under the strongest level the axis of the spectrum goes at most, in decibels: silence would flatten it.
const DEEP: f64 = 150.0;
/// Room under the mean for the spectrum of one row, whose levels scatter about it, in decibels.
const UNDER: f64 = 10.0;
/// Room above the strongest level, in decibels.
const ABOVE: f64 = 2.0;

/// The rows of a waterfall.
struct Rows {
    /// The start of the first, and how long one is, in seconds.
    time: [f64; 2],
    levels: Vec<f64>,
    columns: usize,
    /// Frames with lost samples.
    lost: usize,
}

/// The waterfall of all of `lanes`.
pub(crate) fn draw(lanes: &Lanes, settings: &RadioSettings, ((run, shift), progress): (Place, &Progress)) -> Result<Figure, NoChart> {
    let mut frames = Frames::new(lanes, settings, (ChartKind::Waterfall, POINTS))?;
    let rows = rows(lanes, &mut frames, progress)?;
    let (unit, zero) = unit(&lanes.held().symbol());
    let origin = placed(lanes.held().origin(), shift);
    let mut waterfall = Waterfall::new(frames.frequency, rows.time, rows.columns, rows.levels, unit.as_str());
    waterfall.colours = settings.colours;
    let (mut chart, got) = waterfall.draw()?;
    let lowest = got.mean.iter().copied().filter(|level| level.is_finite()).fold(got.strongest.level, f64::min);
    let lowest = (lowest - UNDER).max(got.strongest.level - DEEP);
    steady(&mut chart, [lowest, got.strongest.level + ABOVE]);

    let [start, long] = rows.time;
    let count = waterfall.levels.len() / rows.columns;
    let spans = (0..count).map(|row| start + long * row as f64).map(|from| stretch(origin, [from, from + long]));
    let moments = Moments {
        track: lanes.track,
        spans: spans.collect(),
        marks_a_span: rows.columns,
    };
    let mut notes = lanes.notes();
    notes.push(origin_note(origin));
    let long_text = Unit::new("s").text(format!("{long:.2e}").parse().unwrap_or(long));
    notes.push(format!(
        "A row is {long_text} long, a column {} wide: frames of {} samples.",
        hertz(frames.frequency[1]),
        frames.points()
    ));
    notes.push(zero);
    if rows.lost > 0 {
        notes.push(format!("{} frames with lost samples are left out.", rows.lost));
    }
    let strongest = got.strongest;
    let read = json!({
        "unit": unit,
        "rows": count,
        "row_s": long,
        "column_hz": frames.frequency[1],
        "strongest": {
            "level": strongest.level,
            "frequency_hz": strongest.frequency,
            "at_s": seconds(origin) + strongest.time,
        },
        "middle_level": got.middle,
        "rows_not_recorded": got.missing,
    });
    Ok(Figure {
        chart: noted(chart, notes),
        run: Some(run),
        origin: Some(origin),
        read,
        leads: HashMap::new(),
        moments: HashMap::from([([1, 0], moments)]),
        rows: Some([1, 0]),
        sweep: None,
        is_of_samples: true,
    })
}

// spirit-level: allow(exact-units-quantity) seconds, in the plain numbers of a chart's columns
/// `origin` in seconds of the session.
fn seconds(origin: Tick) -> f64 {
    origin.0 as f64 / 1e9
}

/// The levels of `lanes` over time: each row the mean power of the frames whose middle lies in it.
fn rows(lanes: &Lanes, frames: &mut Frames, progress: &Progress) -> Result<Rows, NoChart> {
    let step = lanes.held().step();
    let whole = || lanes.stretches().filter(|stretch| stretch.real.len() >= frames.points());
    let first = whole().next().ok_or(NoChart::Empty)?.start;
    let last = whole().last().map_or(first, |stretch| stretch.start + stretch.real.len() as f64 * step);
    let is_one = whole().count() == 1;
    let (hop, columns) = (frames.hop, frames.columns());

    let rows_max = ROWS_MAX.min(CELLS_MAX / columns).max(1);
    // of two hops and more every row within a stretch has a frame, wherever the stretch starts
    let least = if is_one { 1.0 } else { 2.0 };
    let long = hop * ((last - first) / hop / rows_max as f64).ceil().max(least);
    // the middle of the first frame is one hop in: in the middle of a row of one hop
    let start = first + hop / 2.0;
    let count = (((last - hop - start) / long).floor() as usize).saturating_add(1).min(rows_max);

    let mut sums = vec![0.0; count * columns];
    let mut taken = vec![0_u32; count];
    let mut lost = 0;
    for stretch in lanes.stretches() {
        lost += frames.each(stretch, progress, |n, power| {
            let middle = stretch.start + hop * (n as f64 + 1.0);
            let row = (((middle - start) / long).floor() as usize).min(count - 1);
            taken[row] += 1;
            let into = &mut sums[row * columns..(row + 1) * columns];
            into.iter_mut().zip(power).for_each(|(sum, power)| *sum += f64::from(*power));
        })?;
    }
    for (row, taken) in sums.chunks_mut(columns).zip(&taken) {
        let mean = |sum: f64| if *taken == 0 { f64::NAN } else { level(sum / f64::from(*taken)) };
        row.iter_mut().for_each(|sum| *sum = mean(*sum));
    }
    Ok(Rows { time: [start, long], levels: sums, columns, lost })
}

/// Lets the axis of levels of `chart` show `ends` whichever row is drawn over the spectrum, so that it does not jump.
fn steady(chart: &mut Chart, ends: [f64; 2]) {
    let Some(span) = Span::new(ends[0], ends[1]) else { return };
    if let Some(Plane::Xy(plane)) = chart.panes.first_mut().map(|pane| &mut pane.plane)
        && let AxisOf::Own(axis) = &mut plane.y
    {
        **axis = axis.as_ref().clone().over(span);
    }
}
