//! One quantity as the colour of the parts of a robot at a time (FILE-37), such as the temperature of its motors.

use crate::moment::{Moment, one_held, one_wanted, taken};
use crate::quantity::factor;
use sw_api_types::SessionTime;
use sw_poses_api::{ColourAtOwned, ColourBindingOwned, ColourScaleOwned, ColourState, ColoursAtOwned, NoValue, PoseSetOwned};
use sw_track_reads::{NumbersAt, NumbersWanted};
use ww_api::prelude::MaxLen;

/// The number of each part `set` colours.
pub(crate) fn wanted(set: &PoseSetOwned) -> impl Iterator<Item = NumbersWanted> + '_ {
    let lanes = set.colour.iter().flat_map(|colour| colour.parts.iter());
    lanes.map(|lane| one_wanted(&lane.source, &lane.number))
}

/// The parts `set` colours at a time, from the numbers `said` of [wanted].
pub(crate) fn colours_of((set, at): (&PoseSetOwned, SessionTime), said: &[NumbersAt]) -> Vec<ColourAtOwned> {
    let Some(colour) = &set.colour else { return Vec::new() };
    let parts = colour.parts.iter().zip(said).map(|(lane, said)| ColourAtOwned {
        part: lane.part.clone(),
        state: state_of((colour, at), said).unwrap_or_else(|why| ColourState::NoValue { why }),
    });
    parts.collect()
}

fn state_of((colour, at): (&ColourBindingOwned, SessionTime), said: &NumbersAt) -> Result<ColourState, NoValue> {
    let (number, held) = one_held(said)?;
    // the unit of the scale stands beside its ends, so that it is no guess
    let times = if number.unit.is_empty() {
        1.0
    } else {
        factor(&number.unit, colour.unit.as_str()).ok_or(NoValue::OtherUnit)?
    };
    let value = number.number * times;
    if !value.is_finite() {
        return Err(NoValue::Absurd);
    }
    Ok(ColourState::Held { value, taken: taken(held, at) })
}

/// Whether a track that tells the unit `told` can colour a part by `colour`; one that tells none is taken in the unit of the scale.
#[must_use]
pub fn takes(colour: &ColourBindingOwned, told: &str) -> bool {
    told.is_empty() || factor(told, colour.unit.as_str()).is_some()
}

/// How far `value` is from the low end of `colour` to the high one: 0 at the low end and below, 1 at the high end and above.
#[must_use]
pub fn share(colour: &ColourBindingOwned, value: f64) -> f64 {
    ((value - colour.low) / (colour.high - colour.low)).clamp(0.0, 1.0)
}

/// The colours of `moment`, which are those of `set`, as the command API tells them.
#[must_use]
pub fn told(set: &PoseSetOwned, moment: &Moment) -> ColoursAtOwned {
    ColoursAtOwned {
        at: moment.at(),
        scale: set.colour.as_ref().map(|colour| ColourScaleOwned {
            name: colour.name.clone(),
            low: colour.low,
            high: colour.high,
            unit: colour.unit.clone(),
        }),
        parts: MaxLen::new(moment.colours().to_vec()).expect("as many as the pose set colours"),
    }
}
