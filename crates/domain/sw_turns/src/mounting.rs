//! How a sensor sits on its thing, from how it stood three times: level, tilted forward and turned left (TL-386).
//!
//! The thing has its nose along X, its left side along Y and its top along Z. Held level, the sensor says which of its directions is
//! the top. Tilted forward the thing turns about its left side, and that is the second direction. The turn to the left is the check:
//! it goes about the top.

use crate::fit::{Degrees, axis, between, cross, length};
use crate::told::mounting_told;
use crate::{Convention, TurnAt};
use core::f64::consts::{FRAC_PI_2, PI};
use core::fmt;
use eventfull_orientation::{Fault, FormOwned, OrientationOwned, SourceOwned, Turn};
use sw_api_types::SessionTime;
use sw_capture_api::CaptureError;
use sw_session_api::OrientationMounting;
use sw_track_reads::{NoNumbers, TrackHost};
use wire_weaver::call::CallError;

/// The least tilt forward and the least turn to the left.
pub const MOTION_MIN: Degrees = Degrees::bounded(20.0);
/// The most that a motion may go about another axis than it should.
pub const ASTRAY_MAX: Degrees = Degrees::bounded(30.0);
/// How near a mounting at right angles must be to be offered.
pub const RIGHT_ANGLES_MAX: Degrees = Degrees::bounded(15.0);

/// How the sensor stood three times, each from its own axes to those of the world with Z up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motions {
    /// The thing held level.
    pub level: Turn,
    /// Its nose tilted down.
    pub forward: Turn,
    /// Level again, and turned to the left.
    pub left: Turn,
}

/// How a sensor sits on its thing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mounted {
    /// As the motions say it.
    pub measured: OrientationMounting,
    /// The nearest one at right angles; `None` where it is farther than [RIGHT_ANGLES_MAX].
    pub right_angled: Option<OrientationMounting>,
    /// How far the measured one is from the nearest at right angles.
    pub apart: Degrees,
    /// How far the motions went astray: the larger angle of the two between the axis of a motion and the one it should have.
    pub astray: Degrees,
}

/// Why three motions say no mounting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MotionFault {
    /// The thing was tilted forward by no more than this.
    NotTilted(Degrees),
    /// It was turned by no more than this.
    NotTurned(Degrees),
    /// Its tilt went so far about the vertical.
    TiltAstray(Degrees),
    /// Its turn went about an axis so far from the vertical.
    TurnAstray(Degrees),
    /// It was turned to the right.
    TurnedRight,
    /// What was read is no turn.
    NoTurn(Fault),
}

/// An agent reads the first 64 bytes of it.
impl fmt::Display for MotionFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotTilted(by) => write!(f, "tilted by {:.0}° only: tilt the nose down by some 45°", by.get()),
            Self::NotTurned(by) => write!(f, "turned by {:.0}° only: turn it, level, some 90° to the left", by.get()),
            Self::TiltAstray(by) => write!(f, "tilted {:.0}° astray: tilt the nose straight down", by.get()),
            Self::TurnAstray(by) => write!(f, "turned {:.0}° astray: keep it level while it turns", by.get()),
            Self::TurnedRight => f.write_str("turned to the right: turn it to the left, seen from above"),
            Self::NoTurn(fault) => write!(f, "its numbers say no turn: {fault}"),
        }
    }
}

impl std::error::Error for MotionFault {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoTurn(fault) => Some(fault),
            Self::NotTilted(_) | Self::NotTurned(_) | Self::TiltAstray(_) | Self::TurnAstray(_) | Self::TurnedRight => None,
        }
    }
}

/// Why a track says no mounting.
#[derive(Debug)]
pub enum NoMounting {
    /// It says no turn at the time of one of the motions, for this reason.
    NoTurn(Motion, String),
    /// The motions say none.
    Motions(MotionFault),
    /// It does not read.
    Unread(CallError<CaptureError>),
}

/// One of the three motions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    /// Held level.
    Level,
    /// Its nose tilted down.
    Forward,
    /// Turned to the left.
    Left,
}

impl Motion {
    /// How the thing is held, in words.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Level => "held level",
            Self::Forward => "tilted forward",
            Self::Left => "turned left",
        }
    }
}

impl fmt::Display for NoMounting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoTurn(motion, why) => write!(f, "where it was {} the track says no turn: {why}", motion.words()),
            Self::Motions(why) => write!(f, "{why}"),
            Self::Unread(why) => write!(f, "the track does not read: {why}"),
        }
    }
}

impl std::error::Error for NoMounting {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Motions(why) => Some(why),
            Self::NoTurn(..) | Self::Unread(_) => None,
        }
    }
}

impl Convention {
    /// How the sensor sits on the thing that was held level, then tilted forward, then turned left at these times of `session`. What the
    /// convention says of a mounting now does not count.
    ///
    /// # Errors
    ///
    /// [NoMounting] where the track says no turn at one of them, or the motions say none.
    pub fn mounting(&self, session: &impl TrackHost, [level, forward, left]: [SessionTime; 3]) -> Result<Mounted, NoMounting> {
        let of = |motion: Motion, at: SessionTime| match self.at(session, at).map_err(NoMounting::Unread)? {
            TurnAt::Held(stands) => Ok(self.without_mounting(stands.pose.turn)),
            TurnAt::NoTurn { fault, .. } => Err(NoMounting::NoTurn(motion, fault.to_string())),
            TurnAt::Missing(why) => Err(NoMounting::NoTurn(motion, missing(why).to_owned())),
        };
        let motions = Motions {
            level: of(Motion::Level, level)?,
            forward: of(Motion::Forward, forward)?,
            left: of(Motion::Left, left)?,
        };
        mounting_of(&motions).map_err(NoMounting::Motions)
    }

    /// The turn of the sensor itself where its thing stands by `turn`.
    fn without_mounting(&self, turn: Turn) -> Turn {
        self.orientation().mounting.map_or(turn, |mounting| turn.after(mounting))
    }
}

/// Why there is no number, in words.
const fn missing(why: NoNumbers) -> &'static str {
    match why {
        NoNumbers::NoTrack => "no recording has it",
        NoNumbers::Unreadable => "it does not read",
        NoNumbers::BeforeFirst => "its first sample comes later",
        NoNumbers::Ended => "its recording ended before",
        NoNumbers::Gap => "samples are missing there",
    }
}

/// How the sensor sits on the thing that made `motions`.
///
/// # Errors
///
/// [MotionFault] for motions too small, or about other axes than asked for.
pub fn mounting_of(motions: &Motions) -> Result<Mounted, MotionFault> {
    let Motions { level, forward, left } = *motions;
    let top = level.back().turned([0.0, 0.0, 1.0]);
    let tilt_astray = tilt_astray((level, forward), top)?;
    let turn_astray = turn_astray((level, left), top)?;
    // the left side: the axis of the tilt, put at right angles to the top
    let tilt = axis(level.back().after(forward));
    let side = unit(cross(top, cross(tilt, top)));
    let turn = by_rows([cross(side, top), side, top])?;
    let nearest = Turn::right_angled()
        .into_iter()
        .min_by(|one, other| one.angle_to(turn).total_cmp(&other.angle_to(turn)));
    let nearest = nearest.unwrap_or(Turn::NONE);
    let apart = degrees(nearest.angle_to(turn));
    Ok(Mounted {
        measured: mounting_told(turn),
        right_angled: (apart.get() <= RIGHT_ANGLES_MAX.get()).then(|| mounting_told(nearest)),
        apart,
        astray: degrees(tilt_astray.max(turn_astray)),
    })
}

/// How far, in radians, the tilt from `level` to `forward` went about the `top` too.
fn tilt_astray((level, forward): (Turn, Turn), top: [f64; 3]) -> Result<f64, MotionFault> {
    let by = degrees(level.angle_to(forward));
    if by.get() < MOTION_MIN.get() {
        return Err(MotionFault::NotTilted(by));
    }
    let astray = (between(axis(level.back().after(forward)), top) - FRAC_PI_2).abs();
    if degrees(astray).get() > ASTRAY_MAX.get() {
        return Err(MotionFault::TiltAstray(degrees(astray)));
    }
    Ok(astray)
}

/// How far, in radians, the axis of the turn from `level` to `left` is from the `top`.
fn turn_astray((level, left): (Turn, Turn), top: [f64; 3]) -> Result<f64, MotionFault> {
    let by = degrees(level.angle_to(left));
    if by.get() < MOTION_MIN.get() {
        return Err(MotionFault::NotTurned(by));
    }
    let astray = between(axis(level.back().after(left)), top);
    if degrees(PI - astray).get() <= ASTRAY_MAX.get() {
        return Err(MotionFault::TurnedRight);
    }
    if degrees(astray).get() > ASTRAY_MAX.get() {
        return Err(MotionFault::TurnAstray(degrees(astray.min(PI - astray))));
    }
    Ok(astray)
}

fn degrees(radians: f64) -> Degrees {
    Degrees::bounded(radians.to_degrees())
}

fn unit(of: [f64; 3]) -> [f64; 3] {
    let length = length(of);
    of.map(|part| part / length)
}

/// The turn whose matrix has these rows.
fn by_rows(rows: [[f64; 3]; 3]) -> Result<Turn, MotionFault> {
    let values = (0..9).map(SourceOwned::channel).collect();
    let matrix = OrientationOwned::of(FormOwned::Matrix { values });
    matrix.pose(rows.as_flattened(), 1.0).map(|pose| pose.turn).map_err(MotionFault::NoTurn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::told::mounting_kept;
    use eventfull_orientation::{AngleOrder, Axis};

    /// How a sensor that sits by `mounting` says a thing that stands so.
    fn said(thing: Turn, mounting: Turn) -> Turn {
        thing.after(mounting)
    }

    /// The motions of a thing that stands `heading` at first, by these angles in degrees.
    fn motions(mounting: Turn, heading: f64, (forward, left): (f64, f64)) -> Motions {
        let level = Turn::about(Axis::Z, heading.to_radians());
        Motions {
            level: said(level, mounting),
            forward: said(level.after(Turn::about(Axis::Y, forward.to_radians())), mounting),
            left: said(Turn::about(Axis::Z, left.to_radians()).after(level), mounting),
        }
    }

    #[test]
    fn each_way_to_sit_at_right_angles_is_found() {
        for (nth, mounting) in Turn::right_angled().into_iter().enumerate() {
            for heading in [0.0, 70.0, 200.0] {
                let found = mounting_of(&motions(mounting, heading, (45.0, 90.0))).expect("good motions");
                let right = mounting_kept(found.right_angled.expect("at right angles"));
                assert!(right.angle_to(mounting) < 1e-6, "{nth}, heading {heading}: {found:?}");
                assert!(mounting_kept(found.measured).angle_to(mounting) < 1e-5, "{nth}, heading {heading}: {found:?}");
                assert!(found.astray.get() < 1e-3, "{found:?}");
            }
        }
    }

    #[test]
    fn a_sensor_that_sits_askew_is_measured_and_no_right_angle_is_offered() {
        let askew = Turn::of_angles(AngleOrder::ROLL_PITCH_YAW, [30.0, -25.0, 130.0].map(f64::to_radians));
        let found = mounting_of(&motions(askew, 40.0, (35.0, 80.0))).expect("good motions");
        assert!(mounting_kept(found.measured).angle_to(askew) < 1e-6, "{found:?}");
        assert_eq!(found.right_angled, None);
        let nearly = Turn::about(Axis::X, 1.45);
        let found = mounting_of(&motions(nearly, 0.0, (35.0, 80.0))).expect("good motions");
        let quarter = mounting_kept(found.right_angled.expect("7 degrees from a right angle"));
        assert!(quarter.angle_to(Turn::about(Axis::X, FRAC_PI_2)) < 1e-6, "{found:?}");
    }

    /// Motions made by hand: some degrees off the axes that were asked for.
    #[test]
    fn a_hand_that_is_not_exact_still_gives_the_right_angles() {
        let mounting = Turn::about(Axis::Z, FRAC_PI_2).after(Turn::about(Axis::X, PI));
        let mut by_hand = motions(mounting, 0.0, (50.0, 85.0));
        let wobble = Turn::of_angles(AngleOrder::ROLL_PITCH_YAW, [4.0, -3.0, 6.0].map(f64::to_radians));
        by_hand.forward = wobble.after(by_hand.forward);
        by_hand.left = wobble.after(by_hand.left);
        let found = mounting_of(&by_hand).expect("good enough");
        let right = mounting_kept(found.right_angled.expect("near a right angle"));
        assert!(right.angle_to(mounting) < 1e-6, "{found:?}");
        assert!(found.astray.get() > 1.0, "{found:?}");
    }

    #[test]
    fn motions_that_say_nothing_are_told_in_words() {
        let none = Turn::NONE;
        let of = |by| mounting_of(&motions(none, 0.0, by));
        assert!(matches!(of((5.0, 90.0)), Err(MotionFault::NotTilted(_))));
        assert!(matches!(of((45.0, 5.0)), Err(MotionFault::NotTurned(_))));
        assert_eq!(of((45.0, -90.0)), Err(MotionFault::TurnedRight));
        let good = motions(none, 0.0, (45.0, 90.0));
        let about_the_top = Motions { forward: good.left, ..good };
        assert!(matches!(mounting_of(&about_the_top), Err(MotionFault::TiltAstray(_))));
        let forward_again = Motions { left: good.forward, ..good };
        assert!(matches!(mounting_of(&forward_again), Err(MotionFault::TurnAstray(_))));
        let said = mounting_of(&forward_again).expect_err("no turn to the left").to_string();
        assert!(said.contains("keep it level"), "{said}");
        let most = Degrees::bounded(180.0);
        let by = [
            MotionFault::NotTilted,
            MotionFault::NotTurned,
            MotionFault::TiltAstray,
            MotionFault::TurnAstray,
        ];
        for fault in by.map(|fault| fault(most)).into_iter().chain([MotionFault::TurnedRight]) {
            let said = fault.to_string();
            assert!(said.len() <= 64, "an agent reads it whole: {said}");
        }
    }
}
