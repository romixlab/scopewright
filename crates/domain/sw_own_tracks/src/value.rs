//! What a program puts on a track.

use crate::Unit;
use core::num::NonZeroU16;
use ww_quantity::DynQuantity;
use ww_si::Quantity;
use ww_si::units::Hertz;

/// One value, which holds until the next of its name.
#[derive(Clone, Debug)]
pub enum Value {
    /// A number without a unit.
    Number(f64),
    /// A number with its unit.
    Quantity(Box<DynQuantity>),
    /// A text: the state something is in.
    Text(String),
}

/// Samples taken at a fixed rate.
#[derive(Clone, Debug)]
pub struct Samples {
    /// The numbers, all channels of one sample after the other. One that is not finite leaves a gap.
    pub values: Vec<f64>,
    /// The unit of the numbers.
    pub unit: Unit,
    /// How many samples a second.
    pub rate: Quantity<Hertz>,
    /// How many numbers a sample has.
    pub channels: NonZeroU16,
}
