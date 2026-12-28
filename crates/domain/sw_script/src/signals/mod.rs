//! Functions over runs of numbers and levels (SCR-13): what a script that makes data would compute for each sample, done
//! for a block of samples at once.
//!
//! A script says what the data is, these do the inner loop. Each gives the same numbers on every machine: a random one
//! comes from a seed, and sines, cosines and roots come from `libm`. What a track of single-precision numbers keeps is
//! computed in single precision.
//!
//! Every function has a most it takes in, and says before its work how much that is ([Work]), so a script pays for it.

mod levels;
mod noise;
mod outline;
mod path;

pub use levels::{LowPass, PULSE_MAX, PulseWidth};
pub use noise::{Noise, POINTS_MAX, POINTS_MIN, Random};
pub use outline::{CELLS_MAX, Picture};
pub use path::{nearest_points, pairs_work, points_along, straight_between};

use sw_api_types::{SessionSpan, SessionTime};
use ww_si::Count;
use ww_si::units::{Item, Step};

/// Longest run of numbers or levels one call gives back: the longest list a script holds.
pub const BLOCK_MAX: usize = 100_000;
/// Most pairs, crossings or samples one call looks at.
const WORK_MAX: u64 = 100_000_000;
/// How many of them are one step of a script.
const A_STEP: u64 = 8;

/// The work of a call, as steps of the script that asks for it.
pub type Work = Count<Step, u64>;

/// Why a function over a run of numbers does not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignalError {
    /// A number of something is outside what the function takes.
    Outside {
        /// What it counts.
        what: &'static str,
        /// The least it takes.
        min: u64,
        /// The most it takes.
        max: u64,
    },
    /// A frame's points are no power of two.
    NoPowerOfTwo,
    /// A ring or a path has an odd number of coordinates, or too few.
    NoPoints,
    /// A number that is infinite or none.
    NotFinite,
    /// A cutoff that is not above 0 and below half the rate.
    BadCutoff,
    /// A time past the end of the session's clock.
    PastClock,
    /// The call would look at more than `WORK_MAX` pairs, crossings or samples.
    TooMuch,
}

impl core::fmt::Display for SignalError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Outside { what, min, max } => write!(f, "{what}: {min} to {max}"),
            Self::NoPowerOfTwo => f.write_str("the points of a frame are a power of two, such as 4096"),
            Self::NoPoints => f.write_str("points are a list of x, y, x, y, with at least one point"),
            Self::NotFinite => f.write_str("a number is infinite or no number"),
            Self::BadCutoff => f.write_str("a cutoff lies above 0 and below half the rate"),
            Self::PastClock => f.write_str("a time lies past the end of the session's clock"),
            Self::TooMuch => f.write_str("this is too much for one call: split it"),
        }
    }
}

impl core::error::Error for SignalError {}

/// `value`, a count of `what` a script gives, when it is `min` to `max`.
fn counted(value: i64, what: &'static str, (min, max): (usize, usize)) -> Result<usize, SignalError> {
    let count = usize::try_from(value).ok().filter(|count| (min..=max).contains(count));
    count.ok_or(SignalError::Outside { what, min: min as u64, max: max as u64 })
}

/// `count` times from `from` on, each `apart` after the one before.
///
/// # Errors
///
/// [SignalError::Outside] for more than [BLOCK_MAX], [SignalError::PastClock] for a time the clock does not reach.
pub fn evenly(from: SessionTime, apart: SessionSpan, count: Count<Item, i64>) -> Result<Vec<SessionTime>, SignalError> {
    let count = counted(count.get(), "times of a call", (0, BLOCK_MAX))?;
    let time = |nth: usize| {
        let after = i64::try_from(nth).ok()?.checked_mul(apart.get())?;
        Some(SessionTime::new(SessionSpan::new(from.raw().checked_add(after)?)))
    };
    (0..count).map(time).collect::<Option<_>>().ok_or(SignalError::PastClock)
}

/// The steps of a call that looks at `looks` things.
fn work(looks: usize) -> Result<Work, SignalError> {
    let looks = looks as u64;
    if looks > WORK_MAX {
        Err(SignalError::TooMuch)
    } else {
        Ok(Count::new(looks.div_ceil(A_STEP)))
    }
}

/// The steps of a call that gives or takes `length` numbers.
#[must_use]
pub fn length_work(length: usize) -> Work {
    Count::new((length as u64).div_ceil(A_STEP))
}

/// `number` in single precision, the nearest there is.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a track of single-precision numbers keeps the nearest one"
)]
fn single(number: f64) -> f32 {
    number as f32
}

/// Each of `numbers` times `factor` and `offset` added, in single precision.
#[must_use]
pub fn scaled(numbers: &[f64], (factor, offset): (f64, f64)) -> Vec<f64> {
    let (factor, offset) = (single(factor), single(offset));
    numbers.iter().map(|number| f64::from(offset + factor * single(*number))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_scaled_in_single_precision() {
        assert_eq!(
            scaled(&[0.0, 0.5], (0.006, 0.0002)),
            [f64::from(0.0002_f32), f64::from(0.0002_f32 + 0.006_f32 * 0.5)]
        );
    }

    #[test]
    fn a_count_outside_its_bounds_and_too_much_work_are_refused() {
        assert_eq!(counted(3, "rows", (1, 3)), Ok(3));
        assert!(counted(0, "rows", (1, 3)).is_err());
        assert!(counted(-1, "rows", (0, 3)).is_err());
        assert_eq!(work(100_000_001), Err(SignalError::TooMuch));
        assert_eq!(work(9), Ok(Count::new(2)));
    }
}
