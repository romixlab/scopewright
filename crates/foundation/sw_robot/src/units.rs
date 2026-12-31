//! The units of a robot: every length in metres, every angle in radians.

use exact_units::Fixed;
use exact_units::prefix::One;
use exact_units::units::{AngularVelocity, Meter, Newton, Radian, Speed, Torque};

/// A length in metres.
pub type Metres = Fixed<Meter, One, f64>;
/// An angle in radians.
pub type Radians = Fixed<Radian, One, f64>;
/// How fast a joint slides.
pub type MetresPerSecond = Fixed<Speed, One, f64>;
/// How fast a joint turns.
pub type RadiansPerSecond = Fixed<AngularVelocity, One, f64>;
/// How hard a joint pushes.
pub type Newtons = Fixed<Newton, One, f64>;
/// How hard a joint turns.
pub type NewtonMetres = Fixed<Torque, One, f64>;

/// `number` metres.
///
/// Two infinities may make no number. That is told as infinitely far, which no robot takes.
pub(crate) fn metres(number: f64) -> Metres {
    Fixed::try_new(number).unwrap_or(Metres::bounded(f64::INFINITY))
}

/// `number` radians; no number is an infinite angle, as for [metres].
pub(crate) fn radians(number: f64) -> Radians {
    Fixed::try_new(number).unwrap_or(Radians::bounded(f64::INFINITY))
}

/// The number in the unit asked for; `None` where it is none.
pub(crate) fn quantity<U>(number: f64) -> Option<Fixed<U, One, f64>> {
    Fixed::try_new(number).ok()
}

/// The largest number a robot may have, in metres, radians or without a unit. Places along the deepest tree stay finite
/// with it.
pub(crate) const NUMBER_MAX: f64 = 1e9;

/// Whether a robot can have the number: finite, and not absurdly large.
pub(crate) fn is_sane(number: f64) -> bool {
    number.abs() <= NUMBER_MAX
}
