//! Whether a burst rings, and how fast.

use alloc::vec::Vec;
use eventfull_dsp::{Complex, Fft};
use exact_units::Count;
use exact_units::units::Sample;

/// The fewest samples a ring is looked for in.
const SAMPLES_MIN: Count<Sample, u32> = Count::new(16);
/// The most: of a longer burst the first ones, which are the strongest.
const SAMPLES_MAX: Count<Sample, u32> = Count::new(1 << 18);
/// The fewest periods a ring has.
const PERIODS_MIN: f64 = 3.0;
/// The least place of the line over its half width: below it a pulse is no ring.
const SHARPNESS_MIN: f64 = 3.0;
/// The least share of the energy without noise that lies in the line.
const SHARE_MIN: f64 = 0.5;
/// How many half widths to both sides of its top the line goes.
const LINE: f64 = 4.0;

/// The power of a spectrum from 0 to half the rate.
struct Spectrum {
    power: Vec<f64>,
    /// Points of the transform.
    points: f64,
}

/// The frequency of the ring of `after`, the samples from the peak on, in periods a sample; None where it does not ring.
pub(crate) fn ring(after: &[f64], noise: f64) -> Option<f64> {
    let samples = after.get(..after.len().min(SAMPLES_MAX.get() as usize))?;
    if samples.len() < SAMPLES_MIN.get() as usize {
        return None;
    }
    let long = samples.len() as f64;
    let spectrum = Spectrum::of(samples)?;
    let scale = samples.iter().fold(0.0_f64, |most, v| most.max(v.abs()));
    let noise = noise / scale;
    let signal = spectrum.all() - spectrum.points * long * noise * noise;
    let (at, top) = spectrum.top()?;
    let half = spectrum.half_width(at, top);
    let place = at as f64 + spectrum.between(at);
    let is_line = place / spectrum.points * long >= PERIODS_MIN && place >= SHARPNESS_MIN * half;
    let share = 2.0 * spectrum.around(at, half) / signal;
    (is_line && signal > 0.0 && share >= SHARE_MIN).then_some(place / spectrum.points)
}

impl Spectrum {
    /// The spectrum of `signal` over its largest value, with as many zeros after it at least; None where all are 0.
    fn of(signal: &[f64]) -> Option<Self> {
        let scale = signal.iter().fold(0.0_f64, |most, v| most.max(v.abs()));
        if scale <= 0.0 {
            return None;
        }
        let points = (signal.len() * 2).next_power_of_two();
        let mut values: Vec<Complex> = signal.iter().map(|v| Complex { re: (v / scale) as f32, im: 0.0 }).collect();
        values.resize(points, Complex::default());
        Fft::new(points).run(&mut values);
        let half = values.iter().take(points / 2 + 1);
        let power = half.map(|v| f64::from(v.re) * f64::from(v.re) + f64::from(v.im) * f64::from(v.im));
        Some(Self { power: power.collect(), points: points as f64 })
    }

    /// The power of both halves.
    fn all(&self) -> f64 {
        let ends = self.power.first().copied().unwrap_or(0.0) + self.power.last().copied().unwrap_or(0.0);
        2.0 * self.power.iter().sum::<f64>() - ends
    }

    /// The highest place and its power, the first of equal ones; None where it is an end of the spectrum.
    fn top(&self) -> Option<(usize, f64)> {
        let mut top = (0, 0.0);
        for (at, power) in self.power.iter().enumerate() {
            if *power > top.1 {
                top = (at, *power);
            }
        }
        (top.0 > 0 && top.0 + 1 < self.power.len()).then_some(top)
    }

    /// Half the width of the line at half its height, 1 at least.
    fn half_width(&self, at: usize, top: f64) -> f64 {
        let is_high = |power: &&f64| **power > top / 2.0;
        let below = self.power.iter().take(at).rev().take_while(is_high).count();
        let above = self.power.iter().skip(at + 1).take_while(is_high).count();
        ((below + above + 2) as f64 / 2.0).max(1.0)
    }

    /// How far the top of a parabola through the place and its neighbours lies from it.
    fn between(&self, at: usize) -> f64 {
        let near: Vec<f64> = self.power.iter().skip(at.saturating_sub(1)).take(3).copied().collect();
        let [before, top, after] = near.as_slice() else { return 0.0 };
        let bend = before - 2.0 * top + after;
        if bend < 0.0 { 0.5 * (before - after) / bend } else { 0.0 }
    }

    /// The power of one half in the line around `at`.
    fn around(&self, at: usize, half: f64) -> f64 {
        let reach = libm::ceil(LINE * half) as usize;
        let from = at.saturating_sub(reach);
        self.power.iter().skip(from).take(at + reach + 1 - from).sum()
    }
}
