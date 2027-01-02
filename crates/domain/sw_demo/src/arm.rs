//! The robot demo (PLAT-87): a small made arm that moves for 8 s, until the encoder of its elbow loses a step.
//!
//! Each joint is one track of two channels, what its encoder measured and its setpoint, so one lane draws both. At [LOST_AT]
//! the elbow's measured angle jumps by [LOST_STEP] and stays that far from its setpoint. The robot and the pose set that binds
//! its joints are texts, [ROBOT] and [POSES]; [write()] computes the angles, the same ones each time.

use crate::DemoError;
use core::f64::consts::TAU;
use core::num::{NonZeroU16, NonZeroU32};
use sw_capture::{Capture, SeriesTrack, Tick, TickSpan, TrackHints, TrackId};
use ww_si::prefix::One;
use ww_si::units::{Degree, Sample};
use ww_si::{Count, Fixed, Magnitude, MaybeNan, Micros};
use ww_tape::Element;

/// An angle in degrees, computed without a check as no step of it can give a NaN.
pub type Degrees = Fixed<Degree, One, f64, MaybeNan>;

/// The name of the demo's pose set, and of the tape its joints are recorded on.
pub const POSE_SET: &str = "arm";

/// Where the robot's file lies in the project.
pub const ROBOT_PATH: &str = "files/models/arm/arm.urdf";

/// The robot's file: a turning column, two links and a gripper, of plain shapes in metres.
pub const ROBOT: &str = include_str!("arm/arm.urdf");

/// The pose set's file: each joint bound to what was measured, its setpoint as the ghost.
pub const POSES: &str = include_str!("arm/arm.kdl");

/// The joints, in the order of their lanes. A track has the name of its joint.
pub const JOINTS: [&str; 3] = ["turn", "shoulder", "elbow"];

/// The joint whose encoder loses a step.
pub const LOST_JOINT: &str = "elbow";

/// The first sample past the lost step, after the start of the recording.
pub const LOST_AT: Micros<u32> = Micros::new(5_000_000);

/// How far the measured elbow is from its setpoint once the step is lost.
pub const LOST_STEP: Degrees = Degrees::of(-15.0);

/// How long the arm moves.
pub const RECORDING: Micros<u32> = Micros::new(8_000_000);

/// How often each joint is sampled, in samples a second.
pub const RATE: NonZeroU32 = NonZeroU32::new(100).expect("above 0");

/// The channels of a joint's track: measured, then setpoint, as [POSES] names them.
const CHANNELS: NonZeroU16 = NonZeroU16::new(2).expect("two");

/// The device the joints' tracks are of, as [POSES] names it, and the sensor on its hand.
pub(crate) const DEVICE: &str = "arm";

/// A joint's setpoint over time: a sine around a middle, a whole number of periods in the recording.
#[derive(Clone, Copy)]
struct Swing {
    middle: Degrees,
    reach: Degrees,
    /// Whole periods, as a number to multiply by.
    periods: f64,
}

/// How each of [JOINTS] moves.
const SWINGS: [Swing; JOINTS.len()] = [
    Swing { middle: Degrees::of(0.0), reach: Degrees::of(40.0), periods: 1.0 },
    Swing {
        middle: Degrees::of(35.0),
        reach: Degrees::of(12.0),
        periods: 2.0,
    },
    Swing {
        middle: Degrees::of(70.0),
        reach: Degrees::of(25.0),
        periods: 3.0,
    },
];

/// The span of the run's own clock the recording covers, from its tick 0.
pub fn span() -> TickSpan {
    TickSpan::new(Tick(0), crate::project::end_of(RECORDING)).expect("the recording lasts")
}

/// Writes the recording whole on `capture`'s run from its tick 0, a track a joint and that of [crate::imu], every track sealed.
/// The track of the sensor is given back: its four numbers are a turn once the project says so.
///
/// # Errors
///
/// [DemoError::Capture] when a track cannot be added, [DemoError::Store] when the store refuses the samples.
pub fn write(capture: &mut Capture) -> Result<TrackId, DemoError> {
    for (joint, swing) in JOINTS.into_iter().zip(SWINGS) {
        let dimensions = [("bus", joint), ("device", DEVICE)];
        let shape = SeriesTrack {
            label: joint,
            dimensions: &dimensions,
            channels: CHANNELS,
            element: Element::F32,
            rate: RATE,
            scale: Magnitude::ONE,
        };
        let (_, mut writer) = capture.add_series(&shape, Tick(0), TrackHints::default()).map_err(DemoError::Capture)?;
        writer.push_samples(&angles(joint, swing)).map_err(DemoError::Store)?;
        writer.seal().map_err(DemoError::Store)?;
    }
    crate::imu::write(capture)
}

/// The samples of `joint`, which moves as `swing`: measured and setpoint in turn, in degrees.
fn angles(joint: &str, swing: Swing) -> Vec<f32> {
    let lost_from = samples_in(LOST_AT).get();
    let all = samples_in(RECORDING).get();
    let frame = |at: u32| {
        let setpoint = swing.at(f64::from(at) / f64::from(all));
        let is_lost = joint == LOST_JOINT && at >= lost_from;
        let measured = if is_lost {
            Degrees::of(setpoint.get() + LOST_STEP.get())
        } else {
            setpoint
        };
        [single(measured), single(setpoint)]
    };
    (0..all).flat_map(frame).collect()
}

/// Samples of a joint in `time`.
const fn samples_in(time: Micros<u32>) -> Count<Sample, u32> {
    Count::new(time.get() / (1_000_000 / RATE.get()))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "an angle in degrees: an f32 tells a hundred-thousandth of one"
)]
fn single(angle: Degrees) -> f32 {
    angle.get() as f32
}

impl Swing {
    /// The angle at `part` of the recording, 0 its start and 1 its end.
    fn at(self, part: f64) -> Degrees {
        Degrees::of(self.middle.get() + self.reach.get() * libm::sin(TAU * self.periods * part))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The measured angle less the setpoint, sample by sample.
    fn errors(joint: &str, swing: Swing) -> Vec<f32> {
        let frames = angles(joint, swing);
        assert_eq!(frames.len(), 1_600, "8 s at 100 samples a second, two channels");
        frames.chunks_exact(2).map(|frame| frame[0] - frame[1]).collect()
    }

    #[test]
    fn the_elbow_loses_its_step_at_the_time_told_and_the_others_lose_none() {
        for (joint, swing) in JOINTS.into_iter().zip(SWINGS) {
            let errors = errors(joint, swing);
            let (before, after) = errors.split_at(500);
            assert!(before.iter().all(|off| *off == 0.0), "{joint} is at its setpoint before 5 s");
            let expected = if joint == LOST_JOINT { -15.0 } else { 0.0 };
            assert!(
                after.iter().all(|off| (off - expected).abs() < 1e-4),
                "{joint} is {expected} degrees off to the end"
            );
        }
    }

    /// A step told apart from the motion: no joint moves nearly as far from one sample to the next by itself.
    #[test]
    fn the_lost_step_is_the_only_jump() {
        for (joint, swing) in JOINTS.into_iter().zip(SWINGS) {
            let measured: Vec<f32> = angles(joint, swing).into_iter().step_by(2).collect();
            let jumps = measured.windows(2).enumerate().filter(|(_, pair)| (pair[1] - pair[0]).abs() > 2.0);
            let jumps: Vec<usize> = jumps.map(|(before, _)| before + 1).collect();
            let expected: &[usize] = if joint == LOST_JOINT { &[500] } else { &[] };
            assert_eq!(jumps, expected, "{joint}");
        }
    }

    /// A visitor of the web build loads it with the page.
    #[test]
    fn the_demo_is_small() {
        let samples: usize = JOINTS
            .into_iter()
            .zip(SWINGS)
            .map(|(joint, swing)| size_of_val(angles(joint, swing).as_slice()))
            .sum();
        let samples = samples + crate::imu::sample_bytes();
        let texts = ROBOT.len() + POSES.len();
        assert!(samples + texts < 32 * 1_024, "{samples} bytes of samples, {texts} bytes of text");
    }
}
