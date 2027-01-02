//! What an operator makes of a sample: its value of those of the first track and, for an operator of two, of the second
//! at the same time. NaN stands for a value that is not there.

use super::{Gains, Op};

/// An operator at work, with what it keeps from a sample to the next.
#[derive(Debug)]
pub(super) struct Maths {
    op: Op,
    gains: Gains,
    /// From one sample to the next, in seconds.
    step: f64,
    /// Each channel's state.
    channels: Vec<Channel>,
}

/// What one channel keeps: its value before, and the integral up to it. NaN before its first value and after a gap.
#[derive(Debug, Clone, Copy)]
struct Channel {
    before: f64,
    sum: f64,
}

impl Channel {
    const START: Self = Self { before: f64::NAN, sum: 0.0 };
}

impl Maths {
    /// `op` over `channels` channels, samples `step` seconds apart.
    pub(super) fn new((op, gains): (Op, Gains), step: f64, channels: usize) -> Self {
        Self { op, gains, step, channels: vec![Channel::START; channels] }
    }

    /// Starts anew: the next sample does not follow on the last.
    pub(super) fn restart(&mut self) {
        self.channels.fill(Channel::START);
    }

    /// Writes into `out` each channel's value of a sample of `first` and the value of the second track there, `second`;
    /// empty for an operator of one track. A track of one channel goes with each. Whether any channel has a value.
    pub(super) fn sample(&mut self, first: &[f64], second: &[f64], out: &mut [f64]) -> bool {
        let of = |values: &[f64], channel: usize| {
            let at = if values.len() == 1 { 0 } else { channel };
            values.get(at).copied().unwrap_or(f64::NAN)
        };
        let (op, gains, step) = (self.op, self.gains, self.step);
        let mut has_value = false;
        for (channel, (out, state)) in out.iter_mut().zip(&mut self.channels).enumerate() {
            let (a, b) = (of(first, channel), of(second, channel) * gains.second);
            let value = gains.result * state.value(op, (a, b), step);
            *out = if value.is_finite() { value } else { f64::NAN };
            has_value |= value.is_finite();
        }
        has_value
    }
}

impl Channel {
    /// What `op` makes of the channel's value `a` and the second track's `b`, `step` seconds after the sample before.
    fn value(&mut self, op: Op, (a, b): (f64, f64), step: f64) -> f64 {
        match op {
            Op::Sum => a + b,
            Op::Difference => a - b,
            Op::Product => a * b,
            Op::Ratio => a / b,
            Op::Scale { factor, offset } => a.mul_add(factor, offset),
            Op::Absolute => a.abs(),
            Op::Derivative => self.slope(a, step),
            Op::Integral => self.area(a, step),
            Op::Unknown(_) => f64::NAN,
        }
    }

    /// The change from the value before to `value`, per second; none at the first.
    fn slope(&mut self, value: f64, step: f64) -> f64 {
        let before = core::mem::replace(&mut self.before, value);
        (value - before) / step
    }

    /// The area under the values from the first to `value`, straight between them: 0 at the first.
    fn area(&mut self, value: f64, step: f64) -> f64 {
        if !value.is_finite() {
            *self = Self::START;
            return f64::NAN;
        }
        let before = core::mem::replace(&mut self.before, value);
        self.sum = if before.is_finite() {
            (before + value).mul_add(step / 2.0, self.sum)
        } else {
            0.0
        };
        self.sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `op` makes of the samples of `first` and `second`, one channel each, half a second apart.
    fn made(op: Op, first: &[f64], second: &[f64]) -> Vec<Option<f64>> {
        let mut maths = Maths::new((op, Gains::default()), 0.5, 1);
        let mut out = [0.0];
        let second = |at: usize| second.get(at..=at).unwrap_or_default();
        let samples = first.iter().enumerate();
        samples.map(|(at, a)| maths.sample(&[*a], second(at), &mut out).then_some(out[0])).collect()
    }

    #[test]
    fn two_tracks_give_the_value_of_each_pair() {
        let (a, b) = ([6.0, -3.0], [2.0, 4.0]);
        assert_eq!(made(Op::Sum, &a, &b), [Some(8.0), Some(1.0)]);
        assert_eq!(made(Op::Difference, &a, &b), [Some(4.0), Some(-7.0)]);
        assert_eq!(made(Op::Product, &a, &b), [Some(12.0), Some(-12.0)]);
        assert_eq!(made(Op::Ratio, &a, &b), [Some(3.0), Some(-0.75)]);
    }

    #[test]
    fn a_ratio_by_zero_has_no_value() {
        assert_eq!(made(Op::Ratio, &[1.0, 0.0, 4.0], &[0.0, 0.0, 2.0]), [None, None, Some(2.0)]);
    }

    #[test]
    fn a_second_without_a_value_gives_none() {
        assert_eq!(made(Op::Sum, &[1.0, 1.0], &[f64::NAN, 1.0]), [None, Some(2.0)]);
    }

    #[test]
    fn one_track_is_scaled_and_made_positive() {
        assert_eq!(made(Op::Scale { factor: 2.0, offset: -1.0 }, &[0.0, 3.0], &[]), [Some(-1.0), Some(5.0)]);
        assert_eq!(made(Op::Absolute, &[-2.5, 2.5], &[]), [Some(2.5), Some(2.5)]);
    }

    #[test]
    fn a_derivative_is_per_second_and_has_none_at_the_first() {
        assert_eq!(made(Op::Derivative, &[1.0, 2.0, 0.0], &[]), [None, Some(2.0), Some(-4.0)]);
    }

    #[test]
    fn an_integral_starts_at_zero_and_anew_after_a_value_that_is_missing() {
        let samples = [2.0, 2.0, 4.0, f64::NAN, 8.0, 8.0];
        assert_eq!(made(Op::Integral, &samples, &[]), [Some(0.0), Some(1.0), Some(2.5), None, Some(0.0), Some(4.0)]);
    }

    #[test]
    fn a_track_of_one_channel_goes_with_each() {
        let mut maths = Maths::new((Op::Product, Gains::default()), 1.0, 2);
        let mut out = [0.0; 2];
        assert!(maths.sample(&[2.0, 3.0], &[10.0], &mut out), "both have a value");
        assert_eq!(out, [20.0, 30.0]);
        assert!(maths.sample(&[10.0], &[2.0, f64::NAN], &mut out), "one has");
        assert!((out[0] - 20.0).abs() < 1e-12, "{out:?}");
        assert!(out[1].is_nan(), "{out:?}");
    }

    #[test]
    fn gains_bring_the_second_to_the_first_and_the_result_to_its_unit() {
        let gains = Gains { second: 0.001, result: 1000.0 };
        let mut maths = Maths::new((Op::Sum, gains), 1.0, 1);
        let mut out = [0.0];
        assert!(maths.sample(&[1.0], &[500.0], &mut out), "a value");
        assert!((out[0] - 1500.0).abs() < 1e-9, "{out:?}");
    }
}
