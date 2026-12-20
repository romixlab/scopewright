//! Scene 4's signals: two PWM outputs whose duties follow the pen, and each one's output through a low-pass filter.
//!
//! Each carrier period holds a centred pulse of whole samples, 20 widths in all. The width rounds the duty with
//! second-order error feedback, so the error moves to high frequencies the filter takes out. The filter is a
//! second-order Butterworth low-pass, as a two-stage RC filter on a PWM pin would be; its output is sampled at 20 kHz.

use crate::pen::{self, POINT_RATE, POINTS};
use core::num::NonZeroU32;
use ww_si::Count;
use ww_si::units::Sample;

/// Samples a second on each PWM lane.
pub(crate) const BIT_RATE: NonZeroU32 = NonZeroU32::new(200_000).expect("above 0");

/// Carrier periods a second.
const CARRIER: u32 = 10_000;

/// Samples of one carrier period: the pulse widths a period can take, less one.
pub(crate) const PERIOD: Count<Sample, u64> = Count::new((BIT_RATE.get() / CARRIER) as u64);

/// Samples a second of each filtered output.
pub(crate) const OUT_RATE: NonZeroU32 = NonZeroU32::new(20_000).expect("above 0");

/// PWM samples to one sample of the filtered output.
const DECIMATION: u64 = (BIT_RATE.get() / OUT_RATE.get()) as u64;

/// Which PWM sample of each [DECIMATION] the filtered output is sampled at: half way, where the carrier's ripple
/// crosses its mean for a centred pulse.
const SAMPLED_AT: u64 = DECIMATION / 2;

/// The filter's cutoff in hertz: 100 times under the carrier, so the carrier's ripple and the rounding noise the error
/// feedback pushes up in frequency are far down. The pen moves slowly enough that its corners stay sharp.
const CUTOFF: f64 = 100.0;

/// Samples of each PWM lane: one per sample of the bit clock while the pen draws the whole path.
pub(crate) const BITS: Count<Sample, u64> = Count::new(POINTS.get() * (BIT_RATE.get() / POINT_RATE.get()) as u64);

/// Carrier periods to one point of the pen's path.
const PERIODS_A_POINT: u64 = (CARRIER / POINT_RATE.get()) as u64;

const _: () = assert!(BIT_RATE.get() % CARRIER == 0 && CARRIER % POINT_RATE.get() == 0, "whole periods a point");
const _: () = assert!(BIT_RATE.get() % OUT_RATE.get() == 0, "whole PWM samples an output sample");

/// A second-order low-pass filter in transposed direct form II.
#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    /// The Butterworth low-pass at [CUTOFF], its state as if `held` had come in forever.
    fn butterworth(held: f64) -> Self {
        let w0 = core::f64::consts::TAU * CUTOFF / f64::from(BIT_RATE.get());
        let alpha = libm::sin(w0) / core::f64::consts::SQRT_2;
        let cos = libm::cos(w0);
        let a0 = 1.0 + alpha;
        let b1 = (1.0 - cos) / a0;
        let mut filter = Self {
            b: [b1 / 2.0, b1, b1 / 2.0],
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        };
        filter.z[1] = (filter.b[2] - filter.a[1]) * held;
        filter.z[0] = (filter.b[1] - filter.a[0]) * held + filter.z[1];
        filter
    }

    /// Takes `x` in and gives the output.
    fn step(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// One PWM output: the error its widths carry on, and its filter.
#[derive(Clone, Copy)]
struct Output {
    /// The rounding errors of the last two periods, the last first.
    error: [f64; 2],
    filter: Biquad,
}

impl Output {
    /// Appends one period at `duty` to `bits` and the filtered samples it gives to `out`; `start` is the period's
    /// first sample.
    fn period(&mut self, duty: f64, start: Count<Sample, u64>, (bits, out): (&mut Vec<bool>, &mut Vec<f32>)) {
        // 20 samples a period: the widths are 0 to 20, exact in an f64.
        #[expect(clippy::cast_precision_loss, reason = "20 samples")]
        let samples = PERIOD.get() as f64;
        let wanted = duty * samples + 2.0 * self.error[0] - self.error[1];
        let width = libm::round(wanted).clamp(0.0, samples);
        self.error = [wanted - width, self.error[0]];
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a width of 0 to 20, whole")]
        let width = width as u64;
        let first = (PERIOD.get() - width) / 2;
        for at in 0..PERIOD.get() {
            let high = (first..first + width).contains(&at);
            bits.push(high);
            let y = self.filter.step(if high { 1.0 } else { 0.0 });
            if (start.get() + at) % DECIMATION == SAMPLED_AT {
                #[expect(clippy::cast_possible_truncation, reason = "a level between 0 and 1 as the lane stores it")]
                out.push(y as f32);
            }
        }
    }
}

/// The two PWM outputs, X and Y, and the pen's path they follow.
pub(crate) struct Pwm {
    path: Vec<[f64; 2]>,
    outputs: [Output; 2],
    /// PWM samples made so far, whole periods.
    made: Count<Sample, u64>,
}

impl Pwm {
    /// The outputs at the path's start, nothing made yet.
    pub(crate) fn new() -> Self {
        let path = pen::path();
        let start = *path.first().expect("the path has its points");
        let output = |duty: f64| Output { error: [0.0; 2], filter: Biquad::butterworth(duty) };
        Self {
            outputs: [output(start[0]), output(start[1])],
            path,
            made: Count::new(0),
        }
    }

    /// PWM samples made so far.
    pub(crate) fn made(&self) -> Count<Sample, u64> {
        self.made
    }

    /// Makes the whole periods up to sample `to`, at most [BITS]: appends each output's PWM samples to `bits` and its
    /// filtered samples to `out`, X first.
    pub(crate) fn make(&mut self, to: Count<Sample, u64>, bits: &mut [Vec<bool>; 2], out: &mut [Vec<f32>; 2]) {
        let to = to.get().min(BITS.get()) / PERIOD.get() * PERIOD.get();
        while self.made.get() < to {
            let duty = self.duty(self.made);
            for (k, output) in self.outputs.iter_mut().enumerate() {
                output.period(duty[k], self.made, (&mut bits[k], &mut out[k]));
            }
            self.made = Count::new(self.made.get() + PERIOD.get());
        }
    }

    /// The duties of the period that starts at sample `start`: between the path's points, in a straight line.
    fn duty(&self, start: Count<Sample, u64>) -> [f64; 2] {
        let period = start.get() / PERIOD.get();
        let index = usize::try_from(period / PERIODS_A_POINT).unwrap_or(usize::MAX);
        let last = self.path.len().saturating_sub(1);
        let (from, to) = (self.path[index.min(last)], self.path[(index + 1).min(last)]);
        // Below 10 periods a point, exact in an f64.
        #[expect(clippy::cast_precision_loss, reason = "a period within its point, below 10")]
        let part = (period % PERIODS_A_POINT) as f64 / PERIODS_A_POINT as f64;
        [from[0] + (to[0] - from[0]) * part, from[1] + (to[1] - from[1]) * part]
    }
}

#[cfg(test)]
mod tests {
    use super::{BITS, Biquad, DECIMATION, OUT_RATE, PERIOD, Pwm};
    use crate::pen::{POINT_RATE, duty_box};
    use ww_si::Count;

    #[test]
    fn a_held_level_settles_on_the_filters_output() {
        let mut filter = Biquad::butterworth(0.0);
        let y = (0..20_000).map(|_| filter.step(0.3)).last().expect("steps");
        assert!((y - 0.3).abs() < 1e-9, "a DC gain of 1: {y}");
        let held = Biquad::butterworth(0.7).step(0.7);
        assert!((held - 0.7).abs() < 1e-12, "a filter begun at its level stays there: {held}");
    }

    #[test]
    fn the_outputs_write_whole_periods_and_one_filtered_sample_each_ten_pwm_samples() {
        let mut pwm = Pwm::new();
        let (mut bits, mut out) = ([Vec::new(), Vec::new()], [Vec::new(), Vec::new()]);
        pwm.make(Count::new(PERIOD.get() * 3 + 7), &mut bits, &mut out);
        assert_eq!(pwm.made().get(), PERIOD.get() * 3, "whole periods only");
        assert_eq!(bits[0].len() as u64, PERIOD.get() * 3);
        assert_eq!(out[1].len() as u64, PERIOD.get() * 3 / DECIMATION);
        pwm.make(Count::new(BITS.get() * 2), &mut bits, &mut out);
        assert_eq!(pwm.made(), BITS, "no more than the path's samples");
    }

    #[test]
    fn the_filtered_outputs_trace_the_path_within_a_fiftieth_of_the_words_height() {
        let mut pwm = Pwm::new();
        let (mut bits, mut out) = ([Vec::new(), Vec::new()], [Vec::new(), Vec::new()]);
        pwm.make(BITS, &mut bits, &mut out);
        let path = pwm.path.clone();
        let (min, max) = duty_box();
        let height = max[1] - min[1];
        // The filter's group delay at low frequencies, about 2.3 ms: 46 samples of the output.
        let delay = 46;
        let per_point = (OUT_RATE.get() / POINT_RATE.get()) as usize;
        for k in 0..2 {
            let worst = out[k]
                .iter()
                .enumerate()
                .skip(delay)
                .step_by(per_point)
                .map(|(i, &y)| (f64::from(y) - path[(i - delay) / per_point][k]).abs())
                .fold(0.0, f64::max);
            assert!(worst < height / 50.0, "output {k} strays {worst} from the path, the word {height} high");
        }
    }
}
