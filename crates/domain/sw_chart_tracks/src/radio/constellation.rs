//! The constellation of a digital modulation, sampled at the middle of each symbol.

use crate::fielded::name_of;
use crate::figure::{Figure, Moments};
use crate::place::placed;
use crate::protocol::{Place, noted};
use crate::radio::source::{Lanes, Stretch};
use crate::timing::stretch;
use crate::{ChartKind, MODULATIONS, NoChart, RadioSettings};
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use sw_capture::Tick;
use ve_chart::Unit;
use ve_chart_kinds::radio::{Complex, Constellation, ConstellationReading, Faults, Scheme};

/// Most symbols drawn.
const SYMBOLS_MAX: usize = 50_000;
/// Places in a symbol that are tried for its middle.
const PLACES: usize = 16;
/// Symbols that each of them is tried on.
const TRIED: usize = 2_000;
/// How near to a sample a moment is that sample, in steps.
const NEAR: f64 = 1e-6;
/// Ticks of the session's clock in a second.
const TICKS_A_SECOND: f64 = 1e9;

/// Symbols and their moments, in seconds from the origin.
#[derive(Default)]
struct Symbols {
    times: Vec<f64>,
    values: Vec<Complex>,
}

/// The constellation of the longest stretch of `lanes`.
pub(crate) fn draw(lanes: &Lanes, settings: &RadioSettings, (run, shift): Place) -> Result<Figure, NoChart> {
    let kind = ChartKind::Constellation;
    let scheme = settings.scheme.scheme().ok_or(NoChart::Lacks(kind, "This modulation has no points."))?;
    let origin = placed(lanes.held().origin(), shift);
    let longest = lanes.stretches().max_by_key(|stretch| stretch.real.len()).ok_or(NoChart::Empty)?;
    let step = lanes.held().step();
    let symbol = settings.symbol.unwrap_or(step);
    if symbol < step * (1.0 - NEAR) {
        return Err(NoChart::Lacks(kind, "A symbol is shorter than the time from one sample to the next."));
    }
    let mut notes = lanes.notes();
    let first = first(longest, (settings, &scheme), (symbol, step, origin), &mut notes);
    let symbols = sampled(longest, [first, symbol, step], SYMBOLS_MAX);
    if symbols.values.is_empty() {
        return Err(NoChart::Empty);
    }
    told(lanes, settings, (longest, &symbols, symbol), &mut notes);
    let (chart, got) = constellation(&symbols, settings, &scheme).draw()?;

    let half = symbol / 2.0;
    let spans: Vec<_> = symbols.times.iter().map(|time| stretch(origin, [time - half, time + half])).collect();
    let moments = Moments { track: lanes.track, spans, marks_a_span: 1 };
    let read = json_of(&got, (settings, &symbols, symbol), origin);
    Ok(Figure {
        chart: noted(chart, notes),
        run: Some(run),
        // across is I
        origin: None,
        read,
        leads: HashMap::new(),
        // the symbols, and the error of each beside them
        moments: HashMap::from([([0, 1], moments.clone()), ([1, 0], moments)]),
        rows: None,
        sweep: None,
        is_of_samples: true,
    })
}

fn constellation(symbols: &Symbols, settings: &RadioSettings, scheme: &Scheme) -> Constellation {
    let mut constellation = Constellation::new(symbols.values.clone(), scheme.clone());
    constellation.levelled = settings.levelled;
    constellation.of_peak = settings.of_peak;
    constellation
}

/// The middle of the first symbol in `stretch`: each sample is one, by the clock given, or where the error is the least.
fn first(
    stretch: Stretch<'_>,
    (settings, scheme): (&RadioSettings, &Scheme),
    (symbol, step, origin): (f64, f64, Tick),
    notes: &mut Vec<String>,
) -> f64 {
    if settings.symbol.is_none() {
        notes.push("No symbol time is set: each sample is taken as one symbol.".to_owned());
        return stretch.start;
    }
    notes.push("The symbol time is taken as exact, and values between two samples from a curve through four.".to_owned());
    if let Some(start) = settings.symbol_start {
        let from = start - origin.0 as f64 / TICKS_A_SECOND;
        return from + ((stretch.start - from) / symbol).ceil() * symbol;
    }
    notes.push("The middle of a symbol is where the error is the least.".to_owned());
    let error = |first: f64| {
        let symbols = sampled(stretch, [first, symbol, step], TRIED);
        let drawn = constellation(&symbols, settings, scheme).draw();
        drawn.map_or(f64::INFINITY, |(_, got)| got.evm)
    };
    let places = (0..PLACES).map(|n| stretch.start + symbol * n as f64 / PLACES as f64);
    let tried = places.map(|first| (first, error(first)));
    tried.min_by(|a, b| a.1.total_cmp(&b.1)).map_or(stretch.start, |(first, _)| first)
}

/// The values of `stretch` at `first` and each `symbol` after it, `most` at most; those with lost samples are left out.
fn sampled(stretch: Stretch<'_>, [first, symbol, step]: [f64; 3], most: usize) -> Symbols {
    let mut symbols = Symbols::default();
    let imaginary = stretch.imaginary.unwrap_or_default();
    for time in (0..most).map(|n| first + symbol * n as f64) {
        let at = (time - stretch.start) / step;
        if at > stretch.real.len() as f64 {
            break;
        }
        if let (Some(re), Some(im)) = (between(stretch.real, at), between(imaginary, at)) {
            symbols.times.push(time);
            symbols.values.push(Complex::new(re, im));
        }
    }
    symbols
}

// spirit-level: allow(exact-units-plain-number) the samples themselves, not how many
/// The value at place `at` of `samples`, from a curve through the four about it; `None` where one is lost or missing.
fn between(samples: &[f32], at: f64) -> Option<f64> {
    let nearest = at.round();
    let is_on_one = (at - nearest).abs() < NEAR;
    let floor = if is_on_one { nearest } else { at.floor() };
    if floor < 0.0 {
        return None;
    }
    let row = floor as usize;
    let sample = |row: usize| samples.get(row).map(|value| f64::from(*value)).filter(|value| value.is_finite());
    if is_on_one {
        return sample(row);
    }
    let [a, b, c, d] = [sample(row.checked_sub(1)?)?, sample(row)?, sample(row + 1)?, sample(row + 2)?];
    let part = at - floor;
    // the cubic whose slope at a sample is that between its neighbours
    let bend = (3.0 * (b - c) + d - a) * part + 2.0 * a - 5.0 * b + 4.0 * c - d;
    Some(b + 0.5 * part * (c - a + part * bend))
}

/// Tells what of `lanes` the `symbols` are, and what they are held against.
fn told(lanes: &Lanes, settings: &RadioSettings, (longest, symbols, symbol): (Stretch<'_>, &Symbols, f64), notes: &mut Vec<String>) {
    if lanes.held().stretches() > 1 {
        notes.push(format!(
            "The recording has {} stretches with gaps between them: the chart is of the longest.",
            lanes.held().stretches()
        ));
    }
    let held = longest.real.len() as f64 * lanes.held().step();
    if held > symbol * (SYMBOLS_MAX as f64 + 1.0) {
        notes.push(format!("The chart is of the first {} symbols, the most it draws.", symbols.values.len()));
    }
    let name = MODULATIONS.iter().find(|(scheme, ..)| *scheme == settings.scheme).map_or("", |(_, _, name)| *name);
    notes.push(format!(
        "The error of a symbol is that to the nearest point of {name}: one past the middle reads too small."
    ));
    if settings.levelled {
        notes.push("The symbols are scaled to the mean power of the points.".to_owned());
    }
}

/// What was read of a constellation.
fn json_of(got: &ConstellationReading, (settings, symbols, symbol): (&RadioSettings, &Symbols, f64), origin: Tick) -> Json {
    let (worst, error) = got.worst;
    let at = symbols.times.get(worst).map(|time| origin.0 as f64 / TICKS_A_SECOND + time);
    let first = symbols.times.first().map(|time| origin.0 as f64 / TICKS_A_SECOND + time);
    json!({
        "scheme": name_of(&MODULATIONS, settings.scheme),
        "symbols": got.errors.len(),
        "symbol_s": symbol,
        "first_symbol_s": first,
        "error_rms": got.evm,
        "error_rms_text": Unit::new("%").text((got.evm * 1e4).round() / 1e2),
        "error_rms_db": got.level,
        "worst": { "symbol": worst, "at_s": at, "error": error },
        "scaled_by": got.scaled,
        "faults": got.faults.as_ref().map_or_else(|why| json!({ "none": why.to_string() }), faults_json),
    })
}

/// The faults told apart, the values with their standard errors.
fn faults_json(faults: &Faults) -> Json {
    let value = |[value, error]: [f64; 2]| json!({ "value": value, "error": error });
    let named = faults.named.iter().map(|named| json!({ "fault": named.fault.to_string(), "share": named.share }));
    json!({
        "named": named.collect::<Vec<_>>(),
        "gain": value(faults.gain),
        "rotation_deg": value(faults.rotation),
        "offset": { "i": faults.offset.re, "q": faults.offset.im, "error": faults.offset_error },
        "imbalance_db": value(faults.imbalance),
        "skew_deg": value(faults.skew),
        "left": faults.left,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_between_samples_lies_on_a_smooth_curve() {
        let samples: Vec<f32> = (0..64).map(|n| (n as f32 * 0.2).sin()).collect();
        for at in [5.0, 5.25, 17.5, 40.9] {
            let value = between(&samples, at).expect("within");
            assert!((value - (at * 0.2).sin()).abs() < 2e-3, "{value} at {at}");
        }
        assert_eq!(between(&samples, 0.5), None, "no sample before the first");
        assert_eq!(between(&samples, 64.0), None);
        assert_eq!(between(&[1.0, f32::NAN], 1.0), None, "a lost one");
    }
}
