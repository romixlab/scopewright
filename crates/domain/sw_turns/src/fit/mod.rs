//! How well each convention fits what an accelerometer and a gyroscope measured beside the numbers (TL-386).
//!
//! A sensor at rest measures which way is up in its own axes, and a convention says the same by the turn it makes of the numbers. A
//! gyroscope measures the axis the sensor turns about, and the convention says it by two turns one after the other. The error of a
//! convention is the angle between what it says and what was measured. Only directions are compared, so the units of both sensors
//! do not matter.

use crate::candidates::{Asked, Candidate, candidates};
use core::f64::consts::PI;
use eventfull_orientation::{OrientationOwned, Turn};
use sw_session_api::MountingAngle;
use ww_si::Count;
use ww_si::units::Item;

/// An angle in degrees.
pub type Degrees = MountingAngle;

/// Fewest moments at rest that decide, and fewest turning ones for a gyroscope to count.
pub const MOMENTS_MIN: Count<Item, u32> = Count::new(40);
/// The tilt that the recording must reach to decide.
pub const TILT_MIN: Degrees = Degrees::bounded(15.0);
/// How many moments must be tilted so far.
pub const TILTED_MIN: Count<Item, u32> = Count::new(10);
/// The largest error of a convention that fits.
pub const ERROR_MAX: Degrees = Degrees::bounded(10.0);
/// How much worse than the best one the next must be.
pub const LEAD_MIN: Degrees = Degrees::bounded(3.0);
/// How many times the error of the best one the next must have.
const LEAD_TIMES: f64 = 1.5;
/// How far the length of what the accelerometer says may be from its usual one while the sensor counts as at rest, as a share.
const REST: f64 = 0.05;
/// The turn from a moment to the later one from which the gyroscope counts.
const TURN_MIN: Degrees = Degrees::bounded(1.0);
/// The part of its largest rate from which the gyroscope counts.
const RATE_MIN: f64 = 0.2;
/// The error of a convention that says no turn while the gyroscope turns.
const NO_TURN: f64 = PI / 2.0;
/// The error of a convention whose numbers say no orientation.
const NO_POSE: f64 = PI;
/// A turn so small, in radians, that it has no axis.
const STILL: f64 = 1e-6;
/// Three angles of which none is larger, in radians, are taken for radians where nobody says the unit: half a turn and a little.
const RADIANS_MAX: f64 = 3.2;

/// What was measured at a moment.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Moment {
    /// The numbers whose convention is looked for; angles in radians where the track tells their unit.
    pub(crate) numbers: Vec<f64>,
    /// What the accelerometer says, in any unit.
    pub(crate) acceleration: Option<[f64; 3]>,
    /// How it turns.
    pub(crate) turning: Option<Turning>,
}

/// How a sensor turns at a moment.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Turning {
    /// The numbers a little later.
    pub(crate) later: Vec<f64>,
    /// What the gyroscope says from the moment until then, in any unit.
    pub(crate) rate: [f64; 3],
}

/// A convention with its error.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    /// The convention.
    pub of: OrientationOwned,
    /// What it is in words.
    pub words: String,
    /// How far its up is from that of the accelerometer, as a root mean square; `None` without one.
    pub up_error: Option<Degrees>,
    /// How far the axis it turns about is from that of the gyroscope, as a root mean square; `None` without one, or where it never
    /// turned.
    pub turn_error: Option<Degrees>,
}

impl Fit {
    /// The larger of its errors.
    #[must_use]
    pub fn error(&self) -> Degrees {
        let of = |error: Option<Degrees>| error.map_or(0.0, |error| error.get());
        Degrees::bounded(of(self.up_error).max(of(self.turn_error)))
    }
}

/// Why no convention is decided.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Doubt {
    /// Nothing was measured that tells which way is up.
    NoAccelerometer,
    /// Too few moments at rest have numbers and an acceleration.
    TooFew(Count<Item, u32>),
    /// The sensor was never tilted by more than this.
    NeverTilted(Degrees),
    /// Even the best has an error that is too large.
    NoneFits(Degrees),
    /// So many fit as well as each other.
    Alike(Count<Item, u32>),
}

impl Doubt {
    /// Why, and what motion decides it.
    #[must_use]
    pub fn words(&self) -> String {
        match self {
            Self::NoAccelerometer => "No accelerometer is recorded beside it, so nothing says which way is up. Record the \
                 accelerometer of the same sensor, or name its track."
                .to_owned(),
            Self::TooFew(found) => format!(
                "Only {} moments at rest have both the numbers and an acceleration, and {} are needed. Record some 20 seconds: tilt \
                 the thing forwards, hold it, tilt it to the side, hold it, and turn it.",
                found.get(),
                MOMENTS_MIN.get()
            ),
            Self::NeverTilted(tilt) => format!(
                "It was never tilted by more than {:.0}°. Tilt it by some 45° forwards, hold it, then to the side, and hold it.",
                tilt.get()
            ),
            Self::NoneFits(error) => format!(
                "None fits: the best is off by {:.0}°. Either the accelerometer has other axes than the numbers, or the numbers are \
                 something else. Shaking spoils it too: move slowly, and hold each tilt.",
                error.get()
            ),
            Self::Alike(many) => format!(
                "{} fit alike. Tilt it by some 45° forwards, hold it, tilt it to the side as well, hold it, and turn it while it is \
                 tilted.",
                many.get()
            ),
        }
    }
}

/// The conventions by how well they fit.
#[derive(Debug, Clone, PartialEq)]
pub struct Ranking {
    /// Each convention, the best first. Empty where nothing was measured to tell them apart.
    pub fits: Vec<Fit>,
    /// Why the first is not to be taken for right; `None` where it is.
    pub doubt: Option<Doubt>,
    /// The moments at rest that were compared with the accelerometer.
    pub at_rest: Count<Item, u32>,
    /// The turning moments that were compared with the gyroscope.
    pub turning: Count<Item, u32>,
    /// How far it was tilted.
    pub tilt: Degrees,
}

/// A moment with the direction that a sensor says at it.
type Measured<'m> = (&'m Moment, [f64; 3]);

/// Scores every convention that `asked` may follow against `moments`.
pub(crate) fn rank(asked: &Asked, moments: &[Moment]) -> Ranking {
    let rest = at_rest(moments);
    let turning = turning(asked, moments);
    let tilt = tilt(&rest);
    let has_acceleration = moments.iter().any(|moment| moment.acceleration.is_some());
    let mut fits = Vec::new();
    if !(rest.is_empty() && turning.is_empty()) {
        fits.extend(candidates(asked).into_iter().map(|one| Fit {
            up_error: rms(rest.iter().map(|(moment, up)| up_error(&one, moment, *up))),
            turn_error: rms(turning.iter().map(|(moment, rate)| turn_error(&one, moment, *rate))),
            of: one.of,
            words: one.words,
        }));
        // a stable sort: of two alike the usual one stays first
        fits.sort_by(|one, other| one.error().get().total_cmp(&other.error().get()));
    }
    let at_rest = count(rest.len());
    let doubt = if !has_acceleration {
        Some(Doubt::NoAccelerometer)
    } else if at_rest.get() < MOMENTS_MIN.get() {
        Some(Doubt::TooFew(at_rest))
    } else if tilt.get() < TILT_MIN.get() {
        Some(Doubt::NeverTilted(tilt))
    } else {
        unclear(&fits)
    };
    Ranking { fits, doubt, at_rest, turning: count(turning.len()), tilt }
}

/// Why the first of `fits` does not stand out.
fn unclear(fits: &[Fit]) -> Option<Doubt> {
    let best = fits.first()?.error();
    if best.get() > ERROR_MAX.get() {
        return Some(Doubt::NoneFits(best));
    }
    let clear = (best.get() + LEAD_MIN.get()).max(best.get() * LEAD_TIMES);
    let alike = fits.iter().take_while(|fit| fit.error().get() < clear).count();
    (alike > 1).then(|| Doubt::Alike(count(alike)))
}

fn count(of: usize) -> Count<Item, u32> {
    Count::new(u32::try_from(of).unwrap_or(u32::MAX))
}

/// The moments at which the accelerometer says its usual length, so that it measures which way is up and nothing else.
fn at_rest(moments: &[Moment]) -> Vec<Measured<'_>> {
    let measured = moments.iter().filter_map(|moment| Some((moment, moment.acceleration?)));
    let measured: Vec<Measured<'_>> = measured.filter(|(_, up)| length(*up).is_finite()).collect();
    let mut lengths: Vec<f64> = measured.iter().map(|(_, up)| length(*up)).collect();
    lengths.sort_by(f64::total_cmp);
    let usual = lengths.get(lengths.len() / 2).copied().unwrap_or_default();
    let is_usual = |up: [f64; 3]| usual > 0.0 && (length(up) - usual).abs() <= usual * REST;
    measured.into_iter().filter(|(_, up)| is_usual(*up)).collect()
}

/// The moments at which the gyroscope turns, and the numbers of `asked` with it: one at rest says only its own error.
fn turning<'m>(asked: &Asked, moments: &'m [Moment]) -> Vec<Measured<'m>> {
    let turned = moments.iter().filter_map(|moment| {
        let turning = moment.turning.as_ref()?;
        let is_turned = turned(asked, (&moment.numbers, &turning.later)) >= TURN_MIN.get().to_radians();
        (is_turned && length(turning.rate).is_finite()).then_some((moment, turning.rate))
    });
    let turned: Vec<Measured<'m>> = turned.collect();
    let largest = turned.iter().map(|(_, rate)| length(*rate)).fold(0.0, f64::max);
    let fast: Vec<_> = turned
        .into_iter()
        .filter(|(_, rate)| largest > 0.0 && length(*rate) >= largest * RATE_MIN)
        .collect();
    if count(fast.len()).get() < MOMENTS_MIN.get() {
        Vec::new()
    } else {
        fast
    }
}

/// How far the numbers turned from `now` to `later`, in radians, whatever their order and direction.
fn turned(asked: &Asked, (now, later): (&[f64], &[f64])) -> f64 {
    let pairs = || now.iter().zip(later);
    match now.len() {
        4 => {
            let along: f64 = pairs().map(|(one, other)| one * other).sum();
            let lengths = size(now) * size(later);
            if lengths > 0.0 {
                2.0 * (along.abs() / lengths).min(1.0).acos()
            } else {
                0.0
            }
        }
        3 => {
            let is_radians = asked.has_unit || now.iter().chain(later).all(|angle| angle.abs() <= RADIANS_MAX);
            let most = pairs().map(|(one, other)| (one - other).abs()).fold(0.0, f64::max);
            if is_radians { most } else { most.to_radians() }
        }
        _ => {
            let apart = pairs().map(|(one, other)| (one - other) * (one - other)).sum::<f64>().sqrt();
            2.0 * (apart / 8.0_f64.sqrt()).min(1.0).asin()
        }
    }
}

/// How far the sensor was tilted: the angle from how it stood first that [TILTED_MIN] moments reach.
fn tilt(rest: &[Measured<'_>]) -> Degrees {
    let first = rest.first().map_or([0.0; 3], |(_, up)| *up);
    let mut angles: Vec<f64> = rest.iter().map(|(_, up)| between(first, *up)).collect();
    angles.sort_by(|one, other| other.total_cmp(one));
    let nth = TILTED_MIN.get().saturating_sub(1) as usize;
    Degrees::bounded(angles.get(nth).copied().unwrap_or_default().to_degrees())
}

impl Candidate {
    /// The turn that `numbers` say by it, from the axes of the sensor to those of the world with Z up.
    fn pose(&self, numbers: &[f64]) -> Option<Turn> {
        let picked: Vec<f64> = self.picks.iter().filter_map(|pick| numbers.get(*pick).copied()).collect();
        // the numbers of a track that tells a unit are in radians already
        self.of.pose(&picked, 1.0).ok().map(|pose| pose.turn)
    }
}

/// The angle between the up of `one` at `moment` and the measured `up`, in radians.
fn up_error(one: &Candidate, moment: &Moment, up: [f64; 3]) -> f64 {
    let said = one.pose(&moment.numbers).map(|pose| pose.back().turned([0.0, 0.0, 1.0]));
    said.map_or(NO_POSE, |said| between(said, up))
}

/// The angle between the axis `one` turns about after `moment` and the measured one of `rate`, in radians.
fn turn_error(one: &Candidate, moment: &Moment, rate: [f64; 3]) -> f64 {
    let later = moment.turning.as_ref().map(|turning| turning.later.as_slice()).unwrap_or_default();
    let Some((now, later)) = one.pose(&moment.numbers).zip(one.pose(later)) else {
        return NO_POSE;
    };
    let axis = axis(now.back().after(later));
    if length(axis) < STILL { NO_TURN } else { between(axis, rate) }
}

/// The axis `turn` turns about the shorter way, as long as the sine of half its angle.
pub(crate) fn axis(turn: Turn) -> [f64; 3] {
    let Turn { w, x, y, z } = turn;
    if w < 0.0 { [-x, -y, -z] } else { [x, y, z] }
}

/// The root of the mean of the squares of `angles`, given in radians; `None` without one.
fn rms(angles: impl Iterator<Item = f64>) -> Option<Degrees> {
    let (sum, many) = angles.fold((0.0, 0_u32), |(sum, many), angle| (sum + angle * angle, many + 1));
    (many > 0).then(|| Degrees::bounded((sum / f64::from(many)).sqrt().to_degrees()))
}

fn size(numbers: &[f64]) -> f64 {
    numbers.iter().map(|number| number * number).sum::<f64>().sqrt()
}

pub(crate) fn length(of: [f64; 3]) -> f64 {
    size(&of)
}

pub(crate) fn dot([ax, ay, az]: [f64; 3], [bx, by, bz]: [f64; 3]) -> f64 {
    ax * bx + ay * by + az * bz
}

/// The direction at right angles to both, as long as the area between them.
pub(crate) fn cross(one: [f64; 3], other: [f64; 3]) -> [f64; 3] {
    // the product of two turns without a w holds it
    let plain = |[x, y, z]: [f64; 3]| Turn { w: 0.0, x, y, z };
    let Turn { x, y, z, .. } = plain(one).after(plain(other));
    [x, y, z]
}

/// The angle between two directions in radians: 0 to half a turn.
pub(crate) fn between(one: [f64; 3], other: [f64; 3]) -> f64 {
    length(cross(one, other)).atan2(dot(one, other))
}

#[cfg(test)]
mod tests;
