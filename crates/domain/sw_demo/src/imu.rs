//! The orientation sensor on the hand of the robot demo's arm (PLAT-87): it tumbles, and some of its samples are lost.
//!
//! Its track has four channels, the quaternion w, x, y and z of [turn]. It turns about its own X axis while that turns about the
//! vertical, so no two moments of the recording look alike. Between [LOST_FROM] and [LOST_UNTIL] no sample came.

use crate::DemoError;
use crate::arm::{DEVICE, RECORDING};
use core::f64::consts::PI;
use core::num::{NonZeroU16, NonZeroU32};
use sw_capture::{Capture, SeriesTrack, Tick, TrackHints, TrackId};
use ww_si::{Magnitude, Micros};
use ww_tape::Element;

/// The name of the sensor's track.
pub const NAME: &str = "imu";

/// How often the sensor is sampled, in samples a second.
pub const RATE: NonZeroU32 = NonZeroU32::new(25).expect("above 0");

/// The first sample that is lost, after the start of the recording.
pub const LOST_FROM: Micros<u32> = Micros::new(3_000_000);

/// The first sample that came again.
pub const LOST_UNTIL: Micros<u32> = Micros::new(3_400_000);

/// The time from one sample to the next.
const PERIOD: Micros<u32> = Micros::new(1_000_000 / RATE.get());

/// The channels of the track: w, x, y and z.
const CHANNELS: NonZeroU16 = NonZeroU16::new(4).expect("four");

/// Whole turns of the sensor's X axis about the vertical in the recording.
const ABOUT_Z: f64 = 1.0;

/// Whole turns of the sensor about its X axis in the recording.
const ABOUT_X: f64 = 2.0;

/// The turn of the sensor `at` a time after the start of the recording, body to world, Z up: w, x, y and z.
#[must_use]
pub fn turn(at: Micros<u32>) -> [f32; 4] {
    let part = f64::from(at.get()) / f64::from(RECORDING.get());
    // a quaternion holds half of each angle
    let (sin_z, cos_z) = libm::sincos(PI * ABOUT_Z * part);
    let (sin_x, cos_x) = libm::sincos(PI * ABOUT_X * part);
    [cos_z * cos_x, cos_z * sin_x, sin_z * sin_x, sin_z * cos_x].map(single)
}

/// Writes the sensor's recording on `capture`'s run from its tick 0, and seals its track, which it gives back.
///
/// # Errors
///
/// [DemoError::Capture] when the track cannot be added, [DemoError::Store] when the store refuses the samples.
pub(crate) fn write(capture: &mut Capture) -> Result<TrackId, DemoError> {
    let dimensions = [("bus", NAME), ("device", DEVICE)];
    let shape = SeriesTrack {
        label: NAME,
        dimensions: &dimensions,
        channels: CHANNELS,
        element: Element::F32,
        rate: RATE,
        scale: Magnitude::ONE,
    };
    let (track, mut writer) = capture.add_series(&shape, Tick(0), TrackHints::default()).map_err(DemoError::Capture)?;
    writer.push_samples(&turns(Micros::new(0), LOST_FROM)).map_err(DemoError::Store)?;
    writer.gap(crate::project::end_of(LOST_UNTIL)).map_err(DemoError::Store)?;
    writer.push_samples(&turns(LOST_UNTIL, RECORDING)).map_err(DemoError::Store)?;
    writer.seal().map_err(DemoError::Store)?;
    Ok(track)
}

/// The turn at each sample from `from` until before `until`, four parts each.
fn turns(from: Micros<u32>, until: Micros<u32>) -> Vec<f32> {
    let times = (from.get()..until.get()).step_by(PERIOD.get() as usize);
    times.flat_map(|at| turn(Micros::new(at))).collect()
}

#[expect(clippy::cast_possible_truncation, reason = "a part of a turn: an f32 tells a ten-millionth of one")]
fn single(part: f64) -> f32 {
    part as f32
}

/// The bytes of all its samples.
#[cfg(test)]
pub(crate) fn sample_bytes() -> usize {
    [(Micros::new(0), LOST_FROM), (LOST_UNTIL, RECORDING)]
        .into_iter()
        .map(|(from, until)| size_of_val(turns(from, until).as_slice()))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sample_is_a_turn_and_the_lost_ones_are_left_out() {
        let (before, after) = (turns(Micros::new(0), LOST_FROM), turns(LOST_UNTIL, RECORDING));
        assert_eq!((before.len(), after.len()), (4 * 75, 4 * 115), "3 s and 4.6 s at 25 samples a second");
        for turn in before.chunks_exact(4).chain(after.chunks_exact(4)) {
            let length: f32 = turn.iter().map(|part| part * part).sum();
            assert!((length - 1.0).abs() < 1e-5, "{turn:?}");
        }
    }

    /// The model is seen to turn, and never jumps.
    #[test]
    fn it_turns_by_a_few_degrees_from_sample_to_sample() {
        let all = turns(Micros::new(0), RECORDING);
        let turns: Vec<&[f32]> = all.chunks_exact(4).collect();
        for pair in turns.windows(2) {
            let along: f32 = pair[0].iter().zip(pair[1]).map(|(one, other)| one * other).sum();
            let degrees = 2.0 * along.abs().min(1.0).acos().to_degrees();
            assert!((1.0..6.0).contains(&degrees), "{degrees} degrees");
        }
    }
}
