//! The eye of a signal.

use crate::NoChart;
use crate::figure::{Figure, Moments};
use crate::place::placed;
use crate::protocol::{Place, noted};
use crate::timing::draw::{spread_json, stretch, value_json};
use crate::timing::signal::Held;
use crate::timing::source::{Lanes, Source, signal_notes};
use crate::timing::{EdgesTaken, TimingSettings};
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use sw_capture::Tick;
use ve_chart::{Mark, Unit};
use ve_chart_kinds::timing::{BitClock, Eye, EyeReading, TimingError};

/// Ticks of the session's clock in a second.
const TICKS_A_SECOND: f64 = 1e9;
/// Hits in the values read at most.
const HITS_MAX: usize = 50;
/// Which of the times between edges, from the shortest, stands for one bit: a tenth of them may be glitches.
const SHORT: usize = 10;
/// How far from it, as shares of it, times count as one bit too.
const ONE_BIT: [f64; 2] = [0.7, 1.4];

/// The eye of the signal in `lanes`.
pub(crate) fn draw(lanes: &Lanes, settings: &TimingSettings, (run, shift): Place) -> Result<Figure, NoChart> {
    let (track, Source::Signal(signal)) = &lanes.main else {
        return Err(NoChart::Signal(eventfull_follow::InputError::NotSeries));
    };
    let held = signal.held();
    let (n, piece, samples) = held.longest().ok_or(NoChart::Empty)?;
    let origin = placed(held.origin(), shift);
    let mut notes = signal_notes(signal, (0, None));
    if held.stretches() > 1 {
        notes.push(format!(
            "The recording has {} stretches with gaps between them: the eye is of the longest.",
            held.stretches()
        ));
    }
    let end = piece.start + samples.len() as f64 * held.step();
    let clock = clock(lanes, (held, n), (settings, origin), [piece.start, end], &mut notes)?;
    let values: Vec<f64> = samples.iter().map(|value| f64::from(*value)).collect();
    let mut eye = Eye::new(piece.start, held.step(), values, clock).unit(held.unit());
    eye.threshold = settings.threshold;
    let ends = held.ends().ok_or(NoChart::Empty)?;
    eye.mask = settings.mask.map(|mask| mask.outlines(ends));
    let (mut chart, got) = eye.draw()?;
    // a hit lies on the outline of the mask: the pointer means the hit, which leads to its bit
    for layer in chart.panes.iter_mut().flat_map(|pane| &mut pane.layers) {
        layer.is_over |= matches!(layer.mark, Mark::Outline(_));
    }
    if got.left_out > 0 {
        notes.push(format!("{} bits with lost samples, or cut by the ends, are left out.", got.left_out));
    }
    // the hits are the last layer
    let hits = got.mask.iter().filter(|mask| mask.failed > 0).flat_map(|mask| &mask.hits);
    let spans: Vec<_> = hits
        .filter_map(|hit| got.bits.get(hit.bit))
        .map(|bit| stretch(origin, [*bit, bit + got.period.value]))
        .collect();
    let last = chart.panes.first().map_or(0, |pane| pane.layers.len().saturating_sub(1));
    let moments = if spans.is_empty() {
        HashMap::new()
    } else {
        HashMap::from([([0, last], Moments { track: *track, spans, marks_a_span: 1 })])
    };
    let read = eye_json(&got, (&held.symbol(), origin));
    Ok(Figure {
        chart: noted(chart, notes),
        run: Some(run),
        // across is the time in a bit
        origin: None,
        read,
        leads: HashMap::new(),
        moments,
        rows: None,
        sweep: None,
        is_of_samples: true,
    })
}

/// Where the bits of stretch `n` of `held` begin: by the clock line, by the clock given, or by the edges of the signal.
/// `within` is the time of the stretch, `origin` its 0 on the session's time.
fn clock(
    lanes: &Lanes,
    (held, n): (&Held, usize),
    (settings, origin): (&TimingSettings, Tick),
    within: [f64; 2],
    notes: &mut Vec<String>,
) -> Result<BitClock, NoChart> {
    if let Some((_, source)) = &lanes.clock {
        let own = settings.of_clock();
        let line = source.edges(&own, own.taken())?;
        let later = held.seconds(i128::from(line.origin.0) - i128::from(held.origin().0));
        let times = line.times.iter().map(|time| time + later);
        let times: Vec<f64> = times.filter(|time| (within[0]..within[1]).contains(time)).collect();
        notes.push("The clock line samples each bit in its middle.".to_owned());
        notes.extend(line.notes.into_iter().map(|note| format!("Clock line: {note}")));
        return Ok(BitClock::Sampled(times));
    }
    match (settings.bit, settings.bit_start) {
        (Some(period), Some(start)) => Ok(BitClock::Known { start: start - origin.0 as f64 / TICKS_A_SECOND, period }),
        (Some(near), None) => Ok(BitClock::Recovered(near)),
        (None, _) => {
            let edges = held.edges(held.level(settings)?, EdgesTaken::Both, Some(n));
            let few = TimingError::TooFew { what: "edges", got: edges.len(), want: 2 };
            let near = usual_bit(&edges).ok_or(few)?;
            let near_text = Unit::new("s").text(format!("{near:.2e}").parse().unwrap_or(near));
            notes.push(format!("No bit time is set: the shortest usual time between two edges, {near_text}, is taken."));
            Ok(BitClock::Recovered(near))
        }
    }
}

/// About the time of a bit of a signal with `edges`: the mean of the short times between two of them.
fn usual_bit(edges: &[f64]) -> Option<f64> {
    let mut times: Vec<f64> = edges.windows(2).map(|pair| pair[1] - pair[0]).collect();
    times.sort_unstable_by(f64::total_cmp);
    let short = *times.get(times.len() / SHORT)?;
    let one = times.iter().filter(|time| (ONE_BIT[0] * short..=ONE_BIT[1] * short).contains(*time));
    let (sum, count) = one.fold((0.0, 0_usize), |(sum, count), time| (sum + time, count + 1));
    (count > 0).then(|| sum / count as f64)
}

/// What was read of an eye, its levels in `unit`.
fn eye_json(got: &EyeReading, (unit, origin): (&str, Tick)) -> Json {
    let why = |error: &TimingError| json!({ "none": error.to_string() });
    let levels = got.levels.iter().map(|level| spread_json(level.as_ref().map(|level| &level.spread)));
    let mask = got.mask.as_ref().map(|mask| {
        let first = mask.hits.iter().take(HITS_MAX).map(
            |hit| json!({ "bit": hit.bit, "at_s": origin.0 as f64 / TICKS_A_SECOND + hit.time, "place": hit.place, "level": hit.level }),
        );
        json!({
            "bits_tested": mask.tested,
            "bits_that_hit": mask.failed,
            "share": value_json(mask.share()),
            "share_below_at_95_percent": mask.below(),
            "first_hits": first.collect::<Vec<_>>(),
        })
    });
    json!({
        "unit": unit,
        "bit_s": value_json(got.period),
        "bits": got.bits.len(),
        "bits_left_out": got.left_out,
        "threshold": got.threshold,
        "levels": levels.collect::<Vec<_>>(),
        "height": got.opening.as_ref().map_or_else(why, |opening| value_json(opening.height)),
        "width_s": got.crossings.as_ref().map_or_else(why, |crossings| value_json(crossings.width)),
        "mask": mask,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bit_is_the_shortest_usual_time() {
        // runs of 1, 2 and 3 bits, with one glitch
        let mut edges = vec![0.0];
        for n in 0..60 {
            edges.push(edges[n] + [1.01, 2.0, 0.99, 3.0, 1.0][n % 5]);
        }
        edges.push(edges[60] + 0.05);
        let bit = usual_bit(&edges).expect("a bit");
        assert!((bit - 1.0).abs() < 1e-9, "{bit}");
        assert_eq!(usual_bit(&[1.0]), None);
    }
}
