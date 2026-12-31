//! The numbers of an orientation track as the turn of the base in a world with Z up.
//!
//! The numbers say how the sensor is turned. The mounting says how the sensor sits on the base, and is taken off again.

use crate::units::{Sort, amount};
use sw_poses_api::{BaseBindingOwned, Mounting, NoValue, TurnAxis, TurnDirection, TurnOrder, WorldUp};
use sw_robot::{Axis, Radians, Turn};

/// How far the length of a quaternion may be off 1 before it is told: 1 %.
const LENGTH_OFF_MAX: f64 = 0.01;
/// Half a turn, in radians.
const HALF_TURN: f64 = core::f64::consts::PI;

/// How the base is turned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Turned {
    /// From the base to a world with Z up.
    pub(crate) turn: Turn,
    /// The length of the recorded quaternion, where it is odd.
    pub(crate) odd_length: Option<f64>,
}

/// How many numbers `order` takes; `None` for one of a later version.
pub(crate) const fn numbers_of(order: TurnOrder) -> Option<usize> {
    match order {
        TurnOrder::Wxyz | TurnOrder::Xyzw => Some(4),
        TurnOrder::Fixed { .. } | TurnOrder::Moving { .. } => Some(3),
        TurnOrder::Unknown(_) => None,
    }
}

/// How the base is turned by `numbers`, in the order `base` names; angles are in radians.
///
/// # Errors
///
/// Why they are no orientation.
pub(crate) fn turned(base: &BaseBindingOwned, numbers: &[f64]) -> Result<Turned, NoValue> {
    let (turn, odd_length) = turn_of(base.order, numbers)?;
    let to_world = match base.direction {
        TurnDirection::BodyToWorld => turn,
        TurnDirection::WorldToBody => turn.back(),
        TurnDirection::Unknown(_) => return Err(NoValue::NoNumber),
    };
    let to_world = match base.world {
        WorldUp::ZUp => to_world,
        WorldUp::ZDown => about(TurnAxis::X, HALF_TURN)?.then(to_world),
        WorldUp::Unknown(_) => return Err(NoValue::NoNumber),
    };
    let turn = match base.mounting {
        Some(mounting) => to_world.then(mounted(mounting)?.back()),
        None => to_world,
    };
    Ok(Turned { turn, odd_length })
}

/// The turn `numbers` say in `order`, and the length of a quaternion where it is odd.
fn turn_of(order: TurnOrder, numbers: &[f64]) -> Result<(Turn, Option<f64>), NoValue> {
    match (order, numbers) {
        (TurnOrder::Wxyz, &[w, x, y, z]) | (TurnOrder::Xyzw, &[x, y, z, w]) => quaternion([w, x, y, z]),
        // about axes that stay, the last turn is the outermost
        (TurnOrder::Fixed { first, second, third }, &[a, b, c]) => Ok((in_turn([(third, c), (second, b), (first, a)])?, None)),
        (TurnOrder::Moving { first, second, third }, &[a, b, c]) => Ok((in_turn([(first, a), (second, b), (third, c)])?, None)),
        _ => Err(NoValue::NoNumber),
    }
}

/// The turns about these axes, each about the axes the ones before it have turned.
fn in_turn([outer, middle, inner]: [(TurnAxis, f64); 3]) -> Result<Turn, NoValue> {
    let turn = |(axis, angle)| about(axis, angle);
    Ok(turn(outer)?.then(turn(middle)?).then(turn(inner)?))
}

/// The quaternion made to the length 1, and the length it had where that is odd.
fn quaternion(wxyz: [f64; 4]) -> Result<(Turn, Option<f64>), NoValue> {
    // the largest part is taken out first, so that no square is too large or lost
    let largest = wxyz.iter().fold(0.0_f64, |most, part| most.max(part.abs()));
    if !largest.is_finite() {
        return Err(NoValue::Absurd);
    }
    if largest == 0.0 {
        return Err(NoValue::ZeroLength);
    }
    let wxyz = wxyz.map(|part| part / largest);
    let length = wxyz.iter().map(|part| part * part).sum::<f64>().sqrt() * largest;
    let turn = Turn::from_wxyz(wxyz).ok_or(NoValue::ZeroLength)?;
    Ok((turn, ((length - 1.0).abs() > LENGTH_OFF_MAX).then_some(length)))
}

fn about(axis: TurnAxis, angle: f64) -> Result<Turn, NoValue> {
    let axis = match axis {
        TurnAxis::X => Axis::X,
        TurnAxis::Y => Axis::Y,
        TurnAxis::Z => Axis::Z,
        TurnAxis::Unknown(_) => return Err(NoValue::NoNumber),
    };
    if !angle.is_finite() {
        return Err(NoValue::Absurd);
    }
    Ok(Turn::about(axis, Radians::bounded(angle)))
}

/// How the sensor is turned on the base.
fn mounted(mounting: Mounting) -> Result<Turn, NoValue> {
    let angle = |of| amount(of, Sort::Angle);
    let (roll, pitch, yaw) = (angle(mounting.roll)?, angle(mounting.pitch)?, angle(mounting.yaw)?);
    in_turn([(TurnAxis::Z, yaw), (TurnAxis::Y, pitch), (TurnAxis::X, roll)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{RoleOwned, SourceRefOwned};
    use sw_poses_api::{PoseAmount, PoseUnit, TurnNumbersOwned};
    use sw_robot::{Metres, Position};
    use ww_api::prelude::MaxLen;
    use ww_si::Index;

    const QUARTER: f64 = core::f64::consts::FRAC_PI_2;
    const FIXED_XYZ: TurnOrder = TurnOrder::Fixed { first: TurnAxis::X, second: TurnAxis::Y, third: TurnAxis::Z };
    const MOVING_XYZ: TurnOrder = TurnOrder::Moving { first: TurnAxis::X, second: TurnAxis::Y, third: TurnAxis::Z };

    fn base(order: TurnOrder) -> BaseBindingOwned {
        BaseBindingOwned {
            source: SourceRefOwned {
                role: RoleOwned(MaxLen::new("arm".to_owned()).unwrap()),
                path: MaxLen::new("imu".to_owned()).unwrap(),
            },
            numbers: TurnNumbersOwned::ChannelsFrom(Index::new(0)),
            order,
            unit: None,
            direction: TurnDirection::BodyToWorld,
            world: WorldUp::ZUp,
            mounting: None,
        }
    }

    /// Where a point one metre ahead of the base is, in the world.
    fn ahead(base: &BaseBindingOwned, numbers: &[f64]) -> [f64; 3] {
        let ahead = Position { x: Metres::bounded(1.0), ..Position::default() };
        let at = turned(base, numbers).expect("an orientation").turn.apply(ahead);
        [at.x.get(), at.y.get(), at.z.get()]
    }

    #[track_caller]
    fn near(found: [f64; 3], wanted: [f64; 3]) {
        let off = found.iter().zip(wanted).map(|(found, wanted)| (found - wanted).abs()).fold(0.0, f64::max);
        assert!(off < 1e-9, "{found:?} is not {wanted:?}");
    }

    #[test]
    fn the_order_of_a_quaternion_counts() {
        let half = core::f64::consts::FRAC_1_SQRT_2;
        // a quarter to the left about Z
        near(ahead(&base(TurnOrder::Wxyz), &[half, 0.0, 0.0, half]), [0.0, 1.0, 0.0]);
        near(ahead(&base(TurnOrder::Xyzw), &[0.0, 0.0, half, half]), [0.0, 1.0, 0.0]);
        let back = BaseBindingOwned { direction: TurnDirection::WorldToBody, ..base(TurnOrder::Wxyz) };
        near(ahead(&back, &[half, 0.0, 0.0, half]), [0.0, -1.0, 0.0]);
    }

    #[test]
    fn fixed_and_moving_axes_differ_once_two_angles_are_there() {
        // a quarter about X, then a quarter about Z: about fixed axes the nose goes left, about moving ones up
        near(ahead(&base(FIXED_XYZ), &[QUARTER, 0.0, QUARTER]), [0.0, 1.0, 0.0]);
        near(ahead(&base(MOVING_XYZ), &[QUARTER, 0.0, QUARTER]), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_sensor_with_z_down_in_a_world_with_z_down_is_level() {
        let zero = PoseAmount { number: 0.0, unit: PoseUnit::Degree };
        let roll = PoseAmount { number: 180.0, unit: PoseUnit::Degree };
        let mounting = Some(Mounting { roll, pitch: zero, yaw: zero });
        let down = BaseBindingOwned { world: WorldUp::ZDown, mounting, ..base(FIXED_XYZ) };
        near(ahead(&down, &[0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        let turn = turned(&down, &[0.0, 0.0, 0.0]).unwrap().turn;
        assert!(turn.angle().get() < 1e-9, "level, and not upside down");
        // north, east, down: a quarter to the east is to the right
        near(ahead(&down, &[0.0, 0.0, QUARTER]), [0.0, -1.0, 0.0]);
        near(ahead(&down, &[0.0, QUARTER, 0.0]), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn an_odd_length_is_told_and_none_is_no_value() {
        let base = base(TurnOrder::Wxyz);
        assert_eq!(turned(&base, &[1.005, 0.0, 0.0, 0.0]).unwrap().odd_length, None);
        assert_eq!(turned(&base, &[2.0, 0.0, 0.0, 0.0]).unwrap().odd_length, Some(2.0));
        assert_eq!(turned(&base, &[0.0; 4]), Err(NoValue::ZeroLength));
        assert_eq!(turned(&base, &[f64::INFINITY, 0.0, 0.0, 0.0]), Err(NoValue::Absurd));
        assert_eq!(turned(&base, &[1.0, 0.0, 0.0]), Err(NoValue::NoNumber));
    }
}
