//! Equalities: joints that follow others, and loops that stay open here.

use crate::build::DEPTH_MAX;
use crate::error::RobotError;
use crate::notes::{Notes, What};
use crate::tree::{Follow, Joint, JointIndex, at};
use crate::xml::El;
use std::collections::HashMap;

/// Joints by name; of two with one name the first.
type Names = HashMap<String, JointIndex>;

/// Reads the elements of `<equality>`: `<joint>` where one joint follows another by a straight line.
pub(super) fn read<'a>(elements: impl Iterator<Item = El<'a>>, joints: &mut [Joint], notes: &mut Notes) -> Result<(), RobotError> {
    let mut names = Names::new();
    for (number, joint) in (0..).zip(joints.iter()) {
        if let Some(name) = &joint.name {
            names.entry(name.clone()).or_insert(JointIndex::new(number));
        }
    }
    for element in elements {
        let is_off = element.attribute("active") == Some("false");
        match element.tag() {
            _ if is_off => notes.tell(What::Setting { name: "an equality that is not active" }, element),
            "joint" => {
                if !follow(element, &names, joints)? {
                    notes.tell(What::Setting { name: "an equality of joints that is no straight line" }, element);
                }
            }
            "connect" | "weld" => notes.tell(What::OpenLoop, element),
            _ => notes.unread(element),
        }
    }
    Ok(())
}

/// Makes the first joint follow the second; false where that cannot be said by a factor and an offset.
fn follow(element: El<'_>, names: &Names, joints: &mut [Joint]) -> Result<bool, RobotError> {
    let find = |attribute: &'static str| {
        let name = element.needed(attribute)?;
        names.get(name).copied().ok_or_else(|| element.bad(attribute, name))
    };
    let follower = find("joint1")?;
    if element.attribute("joint2").is_none() {
        return Ok(false);
    }
    let leader = find("joint2")?;
    let [start, factor, bends @ ..] = element.numbers::<5>("polycoef")?.unwrap_or([0.0, 1.0, 0.0, 0.0, 0.0]);
    if bends != [0.0; 3] || leads(follower, leader, joints) {
        return Ok(false);
    }
    // the line is between how far each has moved from its rest
    let rest = |joint: JointIndex| joints.get(at(joint)).and_then(|joint| joint.rest);
    let (Some(own), Some(other)) = (rest(follower), rest(leader)) else {
        return Ok(false);
    };
    let (Some(own_rest), Some(other_rest)) = (own.number(), other.number()) else {
        return Ok(false);
    };
    let offset = own.with_number(own_rest + start - factor * other_rest);
    if let Some(joint) = joints.get_mut(at(follower)) {
        joint.follows = Some(Follow { leader, factor, offset });
    }
    Ok(true)
}

/// Whether `first` leads `other`, over any number of joints, or is it, or follows another joint already.
fn leads(first: JointIndex, other: JointIndex, joints: &[Joint]) -> bool {
    let leader = |joint: JointIndex| joints.get(at(joint)).and_then(|joint| joint.follows).map(|follow| follow.leader);
    if leader(first).is_some() {
        return true;
    }
    let chain = std::iter::successors(Some(other), |joint| leader(*joint));
    chain.take(DEPTH_MAX.into()).any(|joint| joint == first)
}
