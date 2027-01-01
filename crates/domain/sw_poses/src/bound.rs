//! What a pose set binds: checked, and changed one binding at a time.

use crate::convention::numbers_of;
use crate::shown::ARROW_SCALE;
pub use crate::units::{Sort, other_dimension};
use crate::units::{amount, meant, sort_of};
use crate::{Answer, unfit};
use sw_api_types::{DataPathOwned, SourceRefOwned, role_is_valid};
use sw_poses_api::{
    BaseBindingOwned, JointBindingOwned, JointScale, Mounting, NumberPickOwned, POSE_JOINTS_MAX, PoseAmount, PoseErrorOwned, PoseSetOwned,
    PoseUnit, ROBOT_NAME_MAX, Sense, SetpointOwned, TurnAxis, TurnDirection, TurnNumbersOwned, TurnOrder, WorldUp,
};
use ww_api::prelude::MaxLen;

/// What a later version made and this one does not know.
pub(crate) const LATER: &str = "it is from a later version";

/// Whether a track that tells the unit `told` counts an angle or a length, which can move a joint.
#[must_use]
pub fn is_position(told: &str) -> bool {
    meant(told, None, None).is_ok()
}

/// A pose set for the robot file `robot` that binds nothing yet.
#[must_use]
pub fn empty(robot: DataPathOwned) -> PoseSetOwned {
    PoseSetOwned {
        robot,
        base: None,
        joints: MaxLen::default(),
        setpoints: MaxLen::default(),
        arrows: MaxLen::default(),
        arrow_scale: ARROW_SCALE,
        colour: None,
        trace: None,
    }
}

/// Binds a joint in `set`, in place of what it was bound to.
///
/// # Errors
///
/// [PoseErrorOwned::BadBinding] for one that means nothing, or for more joints than a set has.
pub fn bind(set: &mut PoseSetOwned, binding: JointBindingOwned) -> Answer<()> {
    check_joint(&binding).map_err(unfit)?;
    if let Some(bound) = set.joints.iter_mut().find(|bound| bound.joint == binding.joint) {
        *bound = binding;
        return Ok(());
    }
    if set.joints.len() >= POSE_JOINTS_MAX {
        return Err(unfit("a pose set binds at most 128 joints"));
    }
    set.joints.push(binding);
    Ok(())
}

/// Takes the binding of `joint` away from `set`, and its setpoint.
///
/// # Errors
///
/// [PoseErrorOwned::NotBound] where it has none.
pub fn unbind(set: &mut PoseSetOwned, joint: &str) -> Answer<()> {
    let bound = set.joints.iter().position(|bound| bound.joint.as_str() == joint);
    set.joints.remove(bound.ok_or(PoseErrorOwned::NotBound)?);
    set.setpoints.retain(|setpoint| setpoint.joint.as_str() != joint);
    Ok(())
}

/// Names the setpoint of a joint `set` binds, in place of the one it had.
///
/// # Errors
///
/// [PoseErrorOwned::NotBound] for a joint without a binding, [PoseErrorOwned::BadBinding] for a setpoint that means nothing.
pub fn bind_setpoint(set: &mut PoseSetOwned, setpoint: SetpointOwned) -> Answer<()> {
    check_joint(&as_binding(set, &setpoint).ok_or(PoseErrorOwned::NotBound)?).map_err(unfit)?;
    if let Some(named) = set.setpoints.iter_mut().find(|named| named.joint == setpoint.joint) {
        *named = setpoint;
        return Ok(());
    }
    // each belongs to a bound joint, so there are never more than a set has room for
    set.setpoints.push(setpoint);
    Ok(())
}

/// Takes the setpoint of `joint` away from `set`.
///
/// # Errors
///
/// [PoseErrorOwned::NotBound] where it has none.
pub fn unbind_setpoint(set: &mut PoseSetOwned, joint: &str) -> Answer<()> {
    let named = set.setpoints.iter().position(|setpoint| setpoint.joint.as_str() == joint);
    set.setpoints.remove(named.ok_or(PoseErrorOwned::NotBound)?);
    Ok(())
}

/// The binding that moves a joint by its `setpoint`: what of it is not said is as the measured one of `set` has it. `None` where
/// `set` does not bind the joint.
#[must_use]
pub fn as_binding(set: &PoseSetOwned, setpoint: &SetpointOwned) -> Option<JointBindingOwned> {
    let measured = set.joints.iter().find(|bound| bound.joint == setpoint.joint)?;
    let scale = setpoint.scale.unwrap_or_else(|| scale_of(measured));
    let (joint, source, number) = (setpoint.joint.clone(), setpoint.source.clone(), setpoint.number.clone());
    Some(scaled((joint, source, number), scale))
}

/// How the number of `binding` becomes the value of its joint.
#[must_use]
pub fn scale_of(binding: &JointBindingOwned) -> JointScale {
    JointScale {
        unit: binding.unit,
        counts_per_turn: binding.counts_per_turn,
        ratio: binding.ratio,
        sense: binding.sense,
        zero: binding.zero,
    }
}

/// The name of a joint.
type JointNamed = MaxLen<String, ROBOT_NAME_MAX>;

/// A joint bound to a number of a source, which becomes its value as `scale` says.
pub(crate) fn scaled(
    (joint, source, number): (JointNamed, SourceRefOwned, NumberPickOwned),
    JointScale { unit, counts_per_turn, ratio, sense, zero }: JointScale,
) -> JointBindingOwned {
    JointBindingOwned { joint, source, number, unit, counts_per_turn, ratio, sense, zero }
}

/// Binds the base in `set`, or takes its binding away.
///
/// # Errors
///
/// [PoseErrorOwned::BadBinding] for one that means nothing.
pub fn bind_base(set: &mut PoseSetOwned, base: Option<BaseBindingOwned>) -> Answer<()> {
    if let Some(base) = &base {
        check_base(base).map_err(unfit)?;
    }
    set.base = base;
    Ok(())
}

/// Refuses a joint whose binding means nothing, whatever its robot is.
pub(crate) fn check_joint(binding: &JointBindingOwned) -> Result<(), &'static str> {
    if binding.joint.is_empty() {
        return Err("the joint has no name");
    }
    check_source(&binding.source)?;
    check_number(&binding.number)?;
    if !(binding.ratio.is_finite() && binding.ratio > 0.0) {
        return Err("the ratio is a number above 0; a joint that moves against its number has the sign -1");
    }
    if matches!(binding.sense, Sense::Unknown(_)) {
        return Err(LATER);
    }
    check_counts(binding)?;
    check_zero(binding)
}

/// Refuses counts of a turn where the number is not in counts, and a number in counts without them.
fn check_counts(binding: &JointBindingOwned) -> Result<(), &'static str> {
    match (binding.unit, binding.counts_per_turn) {
        (_, Some(counts)) if counts.get() == 0 => Err("a turn has at least one count"),
        (Some(PoseUnit::Count), None) => Err("a number in counts needs the counts of a turn"),
        (Some(unit), Some(_)) if unit != PoseUnit::Count => Err("the counts of a turn are for a number in counts"),
        _ => Ok(()),
    }
}

/// Refuses a zero that is no angle or length, or not what the number of the joint is.
fn check_zero(binding: &JointBindingOwned) -> Result<(), &'static str> {
    let zero = binding.zero;
    if !zero.number.is_finite() {
        return Err("the zero is no number");
    }
    if zero.unit == PoseUnit::Count {
        return Err("the zero is an angle or a length, not counts");
    }
    let own = sort_of(zero.unit).ok_or(LATER)?;
    match binding.unit.map(|unit| sort_of(unit).ok_or(LATER)).transpose()? {
        Some(of_number) => amount(zero, of_number)
            .map(|_| ())
            .map_err(|_why| "the zero and the number are not both angles or both lengths"),
        None => amount(zero, own).map(|_| ()).map_err(|_why| LATER),
    }
}

/// Refuses a base whose binding means nothing.
pub(crate) fn check_base(base: &BaseBindingOwned) -> Result<(), &'static str> {
    check_source(&base.source)?;
    let numbers = numbers_of(base.order).ok_or(LATER)?;
    match &base.numbers {
        TurnNumbersOwned::Fields(fields) if fields.len() != numbers => {
            return Err("a quaternion is made of 4 fields, and angles of 3");
        }
        TurnNumbersOwned::Fields(fields) if fields.iter().any(|field| field.0.is_empty()) => return Err("a field has no name"),
        TurnNumbersOwned::ChannelsFrom(first) if usize::from(first.get()) + numbers > usize::from(u16::MAX) => {
            return Err("a track has not that many channels");
        }
        TurnNumbersOwned::Unknown(_) => return Err(LATER),
        TurnNumbersOwned::Fields(_) | TurnNumbersOwned::ChannelsFrom(_) => {}
    }
    check_order(base)?;
    if matches!(base.direction, TurnDirection::Unknown(_)) || matches!(base.world, WorldUp::Unknown(_)) {
        return Err(LATER);
    }
    base.mounting.map_or(Ok(()), check_mounting)
}

fn check_order(base: &BaseBindingOwned) -> Result<(), &'static str> {
    let (first, second, third) = match base.order {
        TurnOrder::Wxyz | TurnOrder::Xyzw if base.unit.is_some() => return Err("a quaternion has no unit"),
        TurnOrder::Wxyz | TurnOrder::Xyzw => return Ok(()),
        TurnOrder::Fixed { first, second, third } | TurnOrder::Moving { first, second, third } => (first, second, third),
        TurnOrder::Unknown(_) => return Err(LATER),
    };
    if [first, second, third].iter().any(|axis| matches!(axis, TurnAxis::Unknown(_))) {
        return Err(LATER);
    }
    if first == second || second == third {
        return Err("two turns about the same axis follow each other");
    }
    match base.unit {
        None => Ok(()),
        Some(PoseUnit::Count) => Err("the angles of an orientation are not in counts"),
        Some(unit) if sort_of(unit) == Some(Sort::Angle) => Ok(()),
        Some(_) => Err("the angles of an orientation are not in a unit of length"),
    }
}

fn check_mounting(mounting: Mounting) -> Result<(), &'static str> {
    let is_angle = |of: PoseAmount| of.number.is_finite() && amount(of, Sort::Angle).is_ok();
    if [mounting.roll, mounting.pitch, mounting.yaw].into_iter().all(is_angle) {
        Ok(())
    } else {
        Err("roll, pitch and yaw of a mounting are angles")
    }
}

/// Refuses a number that no item has.
pub(crate) fn check_number(number: &NumberPickOwned) -> Result<(), &'static str> {
    match number {
        NumberPickOwned::Field(name) if name.is_empty() => Err("the field has no name"),
        NumberPickOwned::Unknown(_) => Err(LATER),
        NumberPickOwned::Whole | NumberPickOwned::Field(_) | NumberPickOwned::Channel(_) => Ok(()),
    }
}

/// Refuses a track that names no device.
pub(crate) fn check_source(source: &SourceRefOwned) -> Result<(), &'static str> {
    if role_is_valid(source.role.0.as_str()) {
        Ok(())
    } else {
        Err("a track is the role of its device, \"/\" and its path there: \"arm/motor1.position\"")
    }
}
