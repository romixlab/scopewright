//! The live numbers of the technical details, each as its place on screen writes it (`ve_dash::Reading`): its digits, its
//! sign and its unit keep their columns, so a value that changes moves nothing beside it.

use eventfull_audio_in::Ppm;
use exact_units::format::{Decimals, Field, SignPlace};
use exact_units::units::{Frame, Hertz};
use exact_units::{Count, Fixed, Index, Nanos, prefix};
use ve_dash::Reading;

/// A clock error: tenths, with a place for the sign, and room for hundreds.
const TENTHS: Field = Field::live(Decimals::Places(1)).room(6);
/// The error of an estimate: tenths, never negative.
const ERROR: Field = Field::live(Decimals::Places(1)).sign(SignPlace::WhenNegative).room(5);
/// A whole count, never negative.
const WHOLE: Field = Field::live(Decimals::Places(0)).sign(SignPlace::WhenNegative);
/// The fitted rate, to a hundredth of a hertz.
const RATE: Field = Field::live(Decimals::Places(2)).sign(SignPlace::WhenNegative).room(10);
/// The residual of the clock's fit, to a microsecond.
const RESIDUAL: Field = Field::live(Decimals::Places(3)).sign(SignPlace::WhenNegative).room(6);
/// How far the device's clock runs from the nominal rate: `−192.2 ppm`.
pub(crate) fn clock_error(ppm: Ppm) -> Reading {
    Reading::plain(TENTHS, Some(ppm.get()), "ppm")
}

/// How far the estimate can be off, either way: `5.8`.
pub(crate) fn estimate_error(ppm: Ppm) -> Reading {
    Reading::plain(ERROR, Some(ppm.get()), "")
}

/// The device's rate as fitted: `95 981.55 Hz`.
pub(crate) fn fitted_rate(rate: Fixed<Hertz, prefix::One, f64>) -> Reading {
    Reading::plain(RATE, Some(rate.get()), "Hz")
}

/// How far the blocks lie from the fit: `0.289 ms`.
pub(crate) fn residual(span: Nanos<u64>) -> Reading {
    Reading::plain(RESIDUAL, Some(span.get() as f64 / 1e6), "ms")
}

/// The frame the stream stands at: `28 800 000`.
pub(crate) fn position(at: Index<Frame, u64>) -> Reading {
    Reading::plain(WHOLE, Some(at.get()), "")
}

/// How full the device's buffer of `buffer` frames is with `queued`: `37 %`.
pub(crate) fn queue(queued: Count<Frame, u32>, buffer: Count<Frame, u32>) -> Reading {
    let share = f64::from(queued.get()) * 100.0 / f64::from(buffer.get().max(1));
    Reading::plain(WHOLE, Some(share), "%").range(0.0, 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queue_is_a_share_of_the_buffer() {
        assert_eq!(queue(Count::new(710), Count::new(1_920)).to_string(), "37 %");
        assert_eq!(queue(Count::new(5), Count::new(0)).to_string(), "500 %", "no division by zero");
    }
}
