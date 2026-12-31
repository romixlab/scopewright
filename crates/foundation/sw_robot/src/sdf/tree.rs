//! From links and joints between any two of them to one tree.

use super::frames::{FrameAt, WORLD};
use super::joint::{Bond, Leader, Mimic};
use super::walk::{Found, Thing};
use crate::build::{Builder, TreeError};
use crate::error::{RobotError, Why};
use crate::notes::{Notes, What};
use crate::tree::{Follow, Joint, JointIndex, JointValue, Kind, Part, PartIndex, Robot, at};
use std::collections::HashMap;

/// The links by which hang together, with the world after the last of them.
struct Groups(Vec<usize>);

impl Groups {
    /// One link that stands for all that hang together with this one.
    fn of(&mut self, link: usize) -> usize {
        let mut at = link;
        while let Some(next) = self.0.get(at).copied().filter(|next| *next != at) {
            // each look halves the way of the next
            let over = self.0.get(next).copied().unwrap_or(next);
            if let Some(there) = self.0.get_mut(at) {
                *there = over;
            }
            at = over;
        }
        at
    }

    fn are_one(&mut self, a: usize, b: usize) -> bool {
        self.of(a) == self.of(b)
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.of(a), self.of(b));
        if let Some(there) = self.0.get_mut(a) {
            *there = b;
        }
    }
}

/// The joints that make a tree. One that would close a loop is left out, which is noted.
fn without_loops<'a>(bonds: Vec<Bond<'a>>, found: &Found<'_>, notes: &mut Notes) -> Result<Vec<Bond<'a>>, RobotError> {
    let world = found.links.len();
    let mut groups = Groups((0..=world).collect());
    let mut is_held = vec![false; world];
    let (mut kept, mut second) = (Vec::new(), Vec::new());
    for bond in bonds {
        let (parent, child) = (bond.parent.map_or(world, at), at(bond.child));
        if groups.are_one(parent, child) {
            notes.tell(What::OpenLoop, bond.thing.element);
        } else if is_held.get(child).copied().unwrap_or(true) {
            second.push(bond);
        } else {
            if let Some(held) = is_held.get_mut(child) {
                *held = true;
            }
            groups.join(parent, child);
            kept.push(bond);
        }
    }
    // a link on two joints is a loop only where both lead to one place in the end
    for bond in second {
        if !groups.are_one(bond.parent.map_or(world, at), at(bond.child)) {
            let part = found.links.get(at(bond.child)).map(|link| link.name.clone()).unwrap_or_default();
            return Err(bond.thing.element.refuse(Why::Tree(TreeError::TwoJoints { part })));
        }
        notes.tell(What::OpenLoop, bond.thing.element);
    }
    Ok(kept)
}

/// The parts and joints of the robot so far.
struct Assembly {
    parts: Vec<Part>,
    joints: Vec<Joint>,
}

/// The joints that stand for one of the file.
struct Made {
    first: JointIndex,
    /// The one of its second axis.
    second: Option<JointIndex>,
}

impl Assembly {
    /// Adds a part without a shape.
    fn part(&mut self, name: Option<&str>) -> PartIndex {
        self.parts.push(Part { name: name.map(str::to_owned), shapes: Vec::new() });
        // one that is out of range is refused with the number of parts in the end
        PartIndex::new(u16::try_from(self.parts.len().saturating_sub(1)).unwrap_or(u16::MAX))
    }

    fn joint(&mut self, joint: Joint) -> JointIndex {
        self.joints.push(joint);
        JointIndex::new(u16::try_from(self.joints.len().saturating_sub(1)).unwrap_or(u16::MAX))
    }

    /// Adds a joint of the file. Between two motions of it stands a part without a name or a shape.
    fn bond(&mut self, bond: &Bond<'_>, mut parent: PartIndex) -> Option<Made> {
        let mut origin = bond.origin;
        let mut made = Vec::with_capacity(bond.motions.len());
        let last = bond.motions.len().saturating_sub(1);
        for (number, motion) in bond.motions.iter().enumerate() {
            let child = if number == last { bond.child } else { self.part(None) };
            made.push(self.joint(Joint {
                name: Some(motion.name(&bond.thing.name)),
                origin: std::mem::take(&mut origin),
                anchor: bond.anchor,
                ..Joint::new(parent, child, motion.kind)
            }));
            parent = child;
        }
        let second = bond.motions.get(1).filter(|motion| motion.suffix == "axis2");
        Some(Made { first: *made.first()?, second: second.and(made.get(1)).copied() })
    }

    /// Lets the joints that stand for one of the file follow what they are said to follow.
    fn follow(&mut self, bond: &Bond<'_>, all: &HashMap<FrameAt, Made>, notes: &mut Notes) -> Result<(), RobotError> {
        let Some(made) = all.get(&bond.thing.frame) else {
            return Ok(());
        };
        for (number, motion) in bond.motions.iter().enumerate() {
            let (leader, factor, offset) = match &motion.follows {
                None => continue,
                Some(Leader::First { factor }) => (Some(made.first), *factor, 0.0),
                Some(Leader::Mimic(mimic)) => (leader(mimic, all, notes)?, mimic.factor, mimic.offset),
            };
            // a joint that does not move follows nothing
            let (Some(leader), Some(zero)) = (leader, motion.kind.zero()) else {
                continue;
            };
            if let Some(joint) = self.joints.get_mut(at(made.first).saturating_add(number)) {
                joint.follows = Some(Follow { leader, factor, offset: zero.with_number(offset) });
            }
        }
        Ok(())
    }

    fn finish(self, name: &str) -> Result<Robot, TreeError> {
        let mut robot = Builder::new(Some(name.to_owned()));
        for part in self.parts {
            robot.part(part)?;
        }
        for joint in self.joints {
            robot.joint(joint)?;
        }
        robot.finish()
    }
}

/// The joint that leads; `None` where it was left out to open a loop, which is noted.
fn leader(mimic: &Mimic<'_>, all: &HashMap<FrameAt, Made>, notes: &mut Notes) -> Result<Option<JointIndex>, RobotError> {
    let Some(made) = all.get(&mimic.leader) else {
        if !mimic.leads_as_joint {
            return Err(mimic.element.bad("joint", mimic.element.needed("joint")?));
        }
        notes.tell(What::Setting { name: "a joint of a closed loop that others follow" }, mimic.element);
        return Ok(None);
    };
    if !mimic.is_second {
        return Ok(Some(made.first));
    }
    made.second.map(Some).ok_or_else(|| mimic.element.bad("axis", "axis2"))
}

/// The robot of these parts, one for each link, and joints.
///
/// Its root is the one link that hangs on none. Where there are several, or the file ties one to the world, it is the
/// world, and a link that nothing holds moves freely in it.
pub(super) fn build(found: &Found<'_>, parts: Vec<Part>, bonds: Vec<Bond<'_>>, notes: &mut Notes) -> Result<Robot, RobotError> {
    let bonds = without_loops(bonds, found, notes)?;
    let mut is_root = vec![true; parts.len()];
    for bond in &bonds {
        if let Some(root) = is_root.get_mut(at(bond.child)) {
            *root = false;
        }
    }
    let roots: Vec<_> = found.links.iter().zip(is_root).filter(|(_, is_root)| *is_root).map(|(link, _)| link).collect();
    let mut all = Assembly { parts, joints: Vec::new() };
    let has_world = roots.len() > 1 || bonds.iter().any(|bond| bond.parent.is_none());
    let world = has_world.then(|| all.part(Some(WORLD)));
    let mut made = HashMap::new();
    for bond in &bonds {
        // one without a parent hangs on the world, which is there then
        if let Some(there) = bond.parent.or(world).and_then(|parent| all.bond(bond, parent)) {
            made.insert(bond.thing.frame, there);
        }
    }
    for bond in &bonds {
        all.follow(bond, &made, notes)?;
    }
    for (world, link) in world.into_iter().flat_map(|world| roots.iter().map(move |link| (world, link))) {
        all.joint(standing(world, link, found));
    }
    all.finish(found.name)
        .map_err(|why| RobotError { file: found.file.clone(), line: None, why: Why::Tree(why) })
}

/// The joint between the world and a link that nothing holds.
fn standing(world: PartIndex, link: &Thing<'_>, found: &Found<'_>) -> Joint {
    let place = found.frames.place(link.frame);
    if found.is_static {
        Joint { origin: place, ..Joint::new(world, link.part, Kind::Fixed) }
    } else {
        Joint {
            rest: Some(JointValue::Place(place)),
            ..Joint::new(world, link.part, Kind::Free)
        }
    }
}
