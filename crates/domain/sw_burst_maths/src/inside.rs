//! The level of a burst that has no quiet samples before it: the one it falls to.

use crate::fit::neighbours;
use crate::level::{Level, mean, median, rms};
use crate::matrix::inverse;
use crate::measure::top;
use crate::ring::ring;
use alloc::vec::Vec;
use exact_units::Count;
use exact_units::units::Sample;

/// The fewest samples after the peak that tell a level.
const SAMPLES_MIN: Count<Sample, u8> = Count::new(64);
/// Parts a pulse is cut into.
const PARTS: usize = 64;
/// The rates searched, per length of the pulse. A slower one cannot be told from a line, which has no level to fall to.
const RATE_MIN: f64 = 1.0;
const RATE_MAX: f64 = 64.0;
/// Rates tried between both, each larger than the one before by the same ratio, and the cuts of the best place after it.
const TRIES: u32 = 60;
const CUTS: u32 = 40;
/// A level and a height stand this many times above their errors, or there is none.
const SURE: f64 = 3.0;
/// The most that neighbouring residuals are alike where they are noise.
const LIKENESS_MAX: f64 = 0.5;
/// What is left below this share is rounding, and need not look like noise.
const LEFT_MIN: f64 = 1e-4;

/// The level of `burst` by its own samples; 0 where they do not tell it.
pub(crate) fn inside(burst: &[f64]) -> Level {
    let middle = median(burst.to_vec());
    let values: Vec<f64> = burst.iter().map(|v| v - middle).collect();
    let after = burst.get(top(&values).0..).unwrap_or_default();
    if after.len() < usize::from(SAMPLES_MIN.get()) {
        return Level::default();
    }
    let about = mean(after);
    let centred: Vec<f64> = after.iter().map(|v| v - about).collect();
    match ring(&centred, 0.0) {
        Some(ring) => of_ring(after, ring),
        None => of_pulse(after),
    }
}

/// The mean over whole periods at the end, where a ring has fallen most.
fn of_ring(after: &[f64], ring: f64) -> Level {
    let periods = libm::floor(after.len() as f64 / 2.0 * ring).max(1.0);
    let long = libm::round(periods / ring) as usize;
    let end = after.get(after.len().saturating_sub(long)..).unwrap_or_default();
    Level { mean: mean(end), ..Level::default() }
}

/// What a pulse falls to, by its means in equal parts, and the noise inside of these.
fn of_pulse(after: &[f64]) -> Level {
    let edge = |part: usize| after.len() * part / PARTS;
    let parts = || (0..PARTS).map(|part| after.get(edge(part)..edge(part + 1)).unwrap_or_default());
    let means: Vec<f64> = parts().map(mean).collect();
    let spreads = parts().zip(&means).skip(PARTS / 2).map(|(part, mean)| rms(part.iter().map(|v| v - mean)));
    let noise = median(spreads.collect());
    let (mean, error) = falls_to(&means).unwrap_or_default();
    Level { mean, noise, error }
}

/// The constant of `height·exp(-rate·t) + level` fitted to `means`, and its error; None where it is not clearly there.
fn falls_to(means: &[f64]) -> Option<(f64, f64)> {
    let rate_at = |place: f64| RATE_MIN * libm::pow(RATE_MAX / RATE_MIN, place);
    let left = |place: f64| line(means, rate_at(place)).map_or(f64::INFINITY, |line| line.rest);
    let rate = rate_at(least(left)?);
    let line = line(means, rate)?;
    let [height_error, error] = line.errors(means, rate)?;
    let about = mean(means);
    let spread: f64 = means.iter().map(|v| (v - about) * (v - about)).sum();
    let is_form = line.rest <= LEFT_MIN * spread || neighbours(line.residuals(means, rate)) <= LIKENESS_MAX;
    let is_there = line.height.abs() > SURE * height_error && line.level.abs() > SURE * error;
    (is_form && is_there).then_some((line.level, error))
}

/// The place from 0 to 1 where `left` is least; None where that is an end.
fn least(left: impl Fn(f64) -> f64) -> Option<f64> {
    let step = 1.0 / f64::from(TRIES);
    let mut best = (f64::INFINITY, 0);
    for at in 0..=TRIES {
        let rest = left(f64::from(at) * step);
        if rest < best.0 {
            best = (rest, at);
        }
    }
    if best.1 == 0 || best.1 == TRIES {
        return None;
    }
    let (mut low, mut high) = (f64::from(best.1 - 1) * step, f64::from(best.1 + 1) * step);
    for _ in 0..CUTS {
        let third = (high - low) / 3.0;
        if left(low + third) <= left(high - third) {
            high -= third;
        } else {
            low += third;
        }
    }
    Some(0.5 * (low + high))
}

/// The middle of each part, the whole length 1, and how far a fall of `rate` has come there.
fn falls(parts: usize, rate: f64) -> impl Iterator<Item = (f64, f64)> {
    let middle = move |part: usize| (part as f64 + 0.5) / parts as f64;
    (0..parts).map(move |part| (middle(part), libm::exp(-rate * middle(part))))
}

/// The best height and level for a rate.
struct Line {
    height: f64,
    level: f64,
    /// The sum of the squared residuals.
    rest: f64,
}

fn line(means: &[f64], rate: f64) -> Option<Line> {
    let about = mean(means);
    let middle = falls(means.len(), rate).map(|(_, fall)| fall).sum::<f64>() / means.len().max(1) as f64;
    let (mut wide, mut both) = (0.0, 0.0);
    for ((_, fall), value) in falls(means.len(), rate).zip(means) {
        wide += (fall - middle) * (fall - middle);
        both += (fall - middle) * (value - about);
    }
    let height = if wide > 0.0 { both / wide } else { return None };
    let mut line = Line { height, level: about - height * middle, rest: 0.0 };
    line.rest = line.residuals(means, rate).map(|off| off * off).sum();
    Some(line)
}

impl Line {
    fn residuals<'m>(&self, means: &'m [f64], rate: f64) -> impl Iterator<Item = f64> + use<'m> {
        let (height, level) = (self.height, self.level);
        falls(means.len(), rate).zip(means).map(move |((_, fall), value)| value - height * fall - level)
    }

    /// The standard errors of the height and the level, the rate not known either.
    fn errors(&self, means: &[f64], rate: f64) -> Option<[f64; 2]> {
        let mut square = [[0.0; 3]; 3];
        for (at, fall) in falls(means.len(), rate) {
            // the rate in units of the height, so that a tiny or a huge signal is none other
            let slopes = [fall, 1.0, -at * fall];
            for (row, slope) in square.iter_mut().zip(slopes) {
                row.iter_mut().zip(slopes).for_each(|(cell, other)| *cell += slope * other);
            }
        }
        let [[height, ..], [_, level, _], _] = inverse(&square)?;
        let free = means.len().checked_sub(3).filter(|free| *free > 0)? as f64;
        Some([height, level].map(|own| libm::sqrt(own.max(0.0) * self.rest / free)))
    }
}
