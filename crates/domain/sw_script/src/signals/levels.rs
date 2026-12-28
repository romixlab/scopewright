//! The levels of a digital output that follows a number by the width of its pulses, and the filter that makes a number of
//! them again.

use super::{BLOCK_MAX, SignalError, counted, single};
use ww_si::Count;
use ww_si::units::Sample;

/// Most samples of one period of [PulseWidth].
pub const PULSE_MAX: u16 = 10_000;

/// An output with one pulse a period, as wide as a number between 0 and 1 says: a PWM.
///
/// The pulse stands in the middle of its period and is whole samples wide. What the width leaves out goes into the next two
/// periods (second-order error feedback), so the mean stays exact and the error moves to high frequencies, where a
/// [LowPass] takes it out.
#[derive(Debug, Clone)]
pub struct PulseWidth {
    period: Count<Sample, u16>,
    /// The rounding errors of the last two periods, the last first.
    error: [f64; 2],
}

impl PulseWidth {
    /// An output of `period`.
    ///
    /// # Errors
    ///
    /// [SignalError::Outside] for a period of none or more than [PULSE_MAX] samples.
    pub fn new(period: Count<Sample, i64>) -> Result<Self, SignalError> {
        let samples = counted(period.get(), "samples of a period", (1, PULSE_MAX.into()))?;
        let period = Count::new(u16::try_from(samples).expect("at most PULSE_MAX"));
        Ok(Self { period, error: [0.0; 2] })
    }

    /// The samples of the periods of `duties`, one period each: 1 while the output is high.
    ///
    /// # Errors
    ///
    /// [SignalError::Outside] for more samples than [BLOCK_MAX], [SignalError::NotFinite] for a duty that is no number.
    #[expect(clippy::cast_precision_loss, reason = "samples of a period, below 2^53")]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a whole width within its period"
    )]
    pub fn levels(&mut self, duties: &[f64]) -> Result<Vec<u8>, SignalError> {
        let period = usize::from(self.period.get());
        let periods_max = BLOCK_MAX / period;
        if duties.len() > periods_max {
            return Err(SignalError::Outside { what: "periods of a call", min: 0, max: periods_max as u64 });
        }
        if !duties.iter().all(|duty| duty.is_finite()) {
            return Err(SignalError::NotFinite);
        }
        let mut levels = Vec::with_capacity(duties.len() * period);
        let samples = period as f64;
        for duty in duties {
            let wanted = duty * samples + 2.0 * self.error[0] - self.error[1];
            let width = libm::round(wanted).clamp(0.0, samples);
            self.error = [wanted - width, self.error[0]];
            let width = width as usize;
            let first = (period - width) / 2;
            levels.extend((0..period).map(|at| u8::from((first..first + width).contains(&at))));
        }
        Ok(levels)
    }
}

/// A second-order Butterworth low-pass filter, as two resistors and two capacitors at a pin are.
#[derive(Debug, Clone)]
pub struct LowPass {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
    /// Samples it took.
    taken: u64,
}

impl LowPass {
    /// The filter at `cutoff` for `rate` samples a second, both in hertz, its state as if `held` had come in for ever.
    ///
    /// # Errors
    ///
    /// [SignalError::BadCutoff] for a cutoff that is not above 0 and below half the rate, [SignalError::NotFinite] for a
    /// held level that is no number.
    pub fn new((cutoff, rate): (f64, f64), held: f64) -> Result<Self, SignalError> {
        if !(cutoff > 0.0 && cutoff < rate / 2.0 && rate.is_finite()) {
            return Err(SignalError::BadCutoff);
        }
        if !held.is_finite() {
            return Err(SignalError::NotFinite);
        }
        let turn = core::f64::consts::TAU * cutoff / rate;
        let (alpha, cos) = (libm::sin(turn) / core::f64::consts::SQRT_2, libm::cos(turn));
        let a0 = 1.0 + alpha;
        let b1 = (1.0 - cos) / a0;
        let (b, a) = ([b1 / 2.0, b1, b1 / 2.0], [-2.0 * cos / a0, (1.0 - alpha) / a0]);
        let z1 = (b[2] - a[1]) * held;
        Ok(Self { b, a, z: [(b[1] - a[0]) * held + z1, z1], taken: 0 })
    }

    fn step(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }

    /// What it gives for `samples`, in single precision: of each `every` samples, counted from the filter's first, the one
    /// at `at`.
    ///
    /// # Errors
    ///
    /// [SignalError::Outside] for no sample of how many, and for a place past them.
    pub fn filtered(&mut self, samples: impl Iterator<Item = f64>, (every, at): (i64, i64)) -> Result<Vec<f64>, SignalError> {
        let every = counted(every, "samples to one given", (1, BLOCK_MAX))?;
        let at = counted(at, "which of them is given, from 0", (0, every - 1))? as u64;
        let mut given = Vec::new();
        for sample in samples {
            let y = self.step(sample);
            if self.taken % every as u64 == at {
                given.push(f64::from(single(y)));
            }
            self.taken += 1;
        }
        Ok(given)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pulses_have_the_mean_of_their_duty_and_stand_in_the_middle() {
        let mut output = PulseWidth::new(Count::new(20)).expect("a period");
        assert_eq!(output.levels(&[0.1]).expect("a period"), [[0; 9].as_slice(), &[1; 2], &[0; 9]].concat());
        let high: usize = output.levels(&[0.333; 1_000]).expect("periods").iter().map(|level| usize::from(*level)).sum();
        assert!((6_657..=6_663).contains(&high), "{high} of 20000 samples are high");
        assert!(output.levels(&[0.5; 5_001]).is_err());
        assert_eq!(output.levels(&[f64::NAN]), Err(SignalError::NotFinite));
    }

    #[test]
    fn a_held_level_stays_and_the_filter_counts_on_over_calls() {
        let mut filter = LowPass::new((100.0, 200_000.0), 0.7).expect("a filter");
        let given = filter.filtered(core::iter::repeat_n(0.7, 13), (10, 5)).expect("samples");
        assert_eq!(given.len(), 1, "the sample at 5");
        assert!((given[0] - 0.7).abs() < 1e-6, "{given:?}");
        assert_eq!(filter.filtered(core::iter::repeat_n(0.7, 3), (10, 5)).expect("samples").len(), 1, "the one at 15");
    }

    #[test]
    fn a_cutoff_that_is_none_and_a_place_past_the_samples_are_refused() {
        assert_eq!(LowPass::new((0.0, 200.0), 0.0).err(), Some(SignalError::BadCutoff));
        assert_eq!(LowPass::new((100.0, 200.0), 0.0).err(), Some(SignalError::BadCutoff));
        let mut filter = LowPass::new((10.0, 200.0), 0.0).expect("a filter");
        assert!(filter.filtered(core::iter::empty(), (10, 10)).is_err());
    }
}
