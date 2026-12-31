//! From parts and joints in any order to a tree that is known to be one.

use crate::file_path;
use crate::tree::{Follow, Joint, JointIndex, JointValue, Part, PartIndex, Robot, at};
use crate::units::is_sane;
use exact_units::Index;
use std::collections::HashSet;
use std::fmt;

/// The most parts of a robot.
pub const PARTS_MAX: u16 = 4_096;
/// The most shapes of all parts together.
pub const SHAPES_MAX: u16 = 16_384;
/// The most joints between the root and a part.
pub const DEPTH_MAX: u16 = 256;

/// Why parts and joints are no robot. A part or a joint without a name is told by its number, from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeError {
    /// There is no part.
    Empty,
    /// More of something than a robot may have.
    TooMany {
        /// What there is too much of.
        what: &'static str,
        /// The most there may be.
        most: u16,
    },
    /// Two parts, or two joints, have one name.
    Twice {
        /// The name.
        name: String,
    },
    /// A joint names a part or a joint that is not there.
    Unknown {
        /// The joint.
        joint: String,
    },
    /// Two joints hold one part: the robot has a closed loop, or a part is there twice.
    TwoJoints {
        /// The part.
        part: String,
    },
    /// The part hangs on itself.
    Loop {
        /// The part.
        part: String,
    },
    /// Two parts hang on none.
    TwoRoots {
        /// The first.
        first: String,
        /// Another.
        other: String,
    },
    /// The joint follows itself, or a joint that has no single number.
    BadFollow {
        /// The joint.
        joint: String,
    },
    /// The joint has a number that is not finite or absurdly large, or a value of another kind of joint.
    BadNumber {
        /// The joint.
        joint: String,
    },
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the robot has no part"),
            Self::TooMany { what, most } => write!(f, "the robot has more than {most} {what}"),
            Self::Twice { name } => write!(f, "the name {name} is there twice"),
            Self::Unknown { joint } => write!(f, "the joint {joint} names a part or a joint that is not there"),
            Self::TwoJoints { part } => write!(f, "the part {part} hangs on two joints, and a robot must be a tree"),
            Self::Loop { part } => write!(f, "the part {part} hangs on itself, and a robot must be a tree"),
            Self::TwoRoots { first, other } => write!(f, "the parts {first} and {other} both hang on no joint"),
            Self::BadFollow { joint } => write!(f, "the joint {joint} follows itself, or a joint without a single number"),
            Self::BadNumber { joint } => write!(f, "the joint {joint} has a number that no robot has"),
        }
    }
}

impl std::error::Error for TreeError {}

/// Takes parts and joints in any order and makes a [Robot] of them.
#[derive(Debug, Default)]
pub struct Builder {
    name: Option<String>,
    parts: Vec<Part>,
    joints: Vec<Joint>,
    shapes: usize,
}

/// A name as an error repeats it, cut short where it is long.
fn told<Of>(name: Option<&String>, index: Index<Of, u16>) -> String {
    name.map_or_else(|| index.get().to_string(), |name| file_path::told(name))
}

impl Builder {
    /// A robot with this name and no parts yet.
    pub fn new(name: Option<String>) -> Self {
        Self { name, ..Self::default() }
    }

    /// Adds a part and says its index.
    pub fn part(&mut self, part: Part) -> Result<PartIndex, TreeError> {
        self.shapes = self.shapes.saturating_add(part.shapes.len());
        if self.shapes > usize::from(SHAPES_MAX) {
            return Err(TreeError::TooMany { what: "shapes", most: SHAPES_MAX });
        }
        let index = next(&self.parts, "parts")?;
        self.parts.push(part);
        Ok(index)
    }

    /// Adds a joint and says its index. Its parts, and the joint it follows, may come later.
    pub fn joint(&mut self, joint: Joint) -> Result<JointIndex, TreeError> {
        let index = next(&self.joints, "joints")?;
        self.joints.push(joint);
        Ok(index)
    }

    /// The robot.
    pub fn finish(mut self) -> Result<Robot, TreeError> {
        no_name_twice(self.parts.iter().filter_map(|part| part.name.as_deref()))?;
        no_name_twice(self.joints.iter().filter_map(|joint| joint.name.as_deref()))?;
        for (number, joint) in (0..).zip(&self.joints) {
            self.check(joint).map_err(|wrong| wrong(told(joint.name.as_ref(), JointIndex::new(number))))?;
        }
        self.follow_the_first()?;
        let (root, order) = self.order()?;
        Ok(Robot {
            name: self.name,
            parts: self.parts,
            joints: self.joints,
            order,
            root,
        })
    }

    /// Refuses a joint that cannot be, whatever the others are.
    fn check(&self, joint: &Joint) -> Result<(), fn(String) -> TreeError> {
        let is_there = |part: PartIndex| at(part) < self.parts.len();
        let leads = |leader: JointIndex| at(leader) < self.joints.len();
        if !is_there(joint.parent) || !is_there(joint.child) || joint.follows.is_some_and(|follow| !leads(follow.leader)) {
            return Err(|joint| TreeError::Unknown { joint });
        }
        let is_right = |value: JointValue| joint.kind.takes(value) && value.is_sane();
        let follows_sanely = joint.follows.is_none_or(|follow| is_sane(follow.factor) && is_right(follow.offset));
        if !joint.origin.is_sane()
            || !joint.anchor.numbers().into_iter().all(is_sane)
            || !joint.rest.is_none_or(is_right)
            || !follows_sanely
        {
            return Err(|joint| TreeError::BadNumber { joint });
        }
        Ok(())
    }

    /// Makes a joint that follows a follower follow the joint that leads them all.
    fn follow_the_first(&mut self) -> Result<(), TreeError> {
        let mut led = Vec::with_capacity(self.joints.len());
        for (number, joint) in (0..).zip(&self.joints) {
            let bad = || told(joint.name.as_ref(), JointIndex::new(number));
            let follow = match joint.follows {
                Some(follow) => Some(self.first(follow).ok_or_else(|| TreeError::BadFollow { joint: bad() })?),
                None => None,
            };
            if follow.is_some_and(|follow| !is_sane(follow.factor) || !follow.offset.is_sane()) {
                return Err(TreeError::BadNumber { joint: bad() });
            }
            led.push(follow);
        }
        for (joint, follow) in self.joints.iter_mut().zip(led) {
            joint.follows = follow;
        }
        Ok(())
    }

    /// `follow` with the leader that follows none; `None` where there is no such, or it has no single number.
    fn first(&self, follow: Follow) -> Option<Follow> {
        let mut factor = follow.factor;
        let mut offset = follow.offset.number()?;
        let mut leader = follow.leader;
        // a chain longer than the deepest tree is taken for a ring
        for _ in 0..DEPTH_MAX {
            let joint = self.joints.get(at(leader))?;
            let Some(next) = joint.follows else {
                let number = joint.kind.zero()?.number();
                let offset = follow.offset.with_number(offset);
                return number.map(|_| Follow { leader, factor, offset });
            };
            offset += factor * next.offset.number()?;
            factor *= next.factor;
            if !is_sane(offset) || !is_sane(factor) {
                return None;
            }
            leader = next.leader;
        }
        None
    }

    fn part_name(&self, part: PartIndex) -> String {
        told(self.parts.get(at(part)).and_then(|part| part.name.as_ref()), part)
    }

    /// The root, and the joints from it outwards.
    fn order(&self) -> Result<(PartIndex, Vec<JointIndex>), TreeError> {
        let root = self.root()?;
        let mut hanging: Vec<Vec<JointIndex>> = vec![Vec::new(); self.parts.len()];
        for (number, joint) in (0..).zip(&self.joints) {
            if let Some(list) = hanging.get_mut(at(joint.parent)) {
                list.push(JointIndex::new(number));
            }
        }
        let order = self.outwards(root, &hanging)?;
        // every part but the root is held once, so what the walk did not reach goes round
        let reached: HashSet<_> = order.iter().map(|joint| joint.get()).collect();
        match (0..).zip(&self.joints).find(|(number, _)| !reached.contains(number)) {
            Some((_, lost)) => Err(TreeError::Loop { part: self.part_name(lost.child) }),
            None => Ok((root, order)),
        }
    }

    /// The one part that hangs on no joint. No part hangs on two.
    fn root(&self) -> Result<PartIndex, TreeError> {
        let mut is_held = vec![false; self.parts.len()];
        for joint in &self.joints {
            if let Some(held) = is_held.get_mut(at(joint.child))
                && std::mem::replace(held, true)
            {
                return Err(TreeError::TwoJoints { part: self.part_name(joint.child) });
            }
        }
        let mut roots = (0..).zip(is_held).filter(|(_, held)| !held).map(|(number, _)| PartIndex::new(number));
        match (roots.next(), roots.next()) {
            (Some(root), None) => Ok(root),
            (Some(first), Some(other)) => Err(TreeError::TwoRoots { first: self.part_name(first), other: self.part_name(other) }),
            (None, _) if self.parts.is_empty() => Err(TreeError::Empty),
            (None, _) => Err(TreeError::Loop { part: self.part_name(PartIndex::new(0)) }),
        }
    }

    /// The joints reached from `root`, each after the one its parent hangs on.
    fn outwards(&self, root: PartIndex, hanging: &[Vec<JointIndex>]) -> Result<Vec<JointIndex>, TreeError> {
        let mut order = Vec::with_capacity(self.joints.len());
        let mut layer = vec![root];
        for _ in 0..=DEPTH_MAX {
            let here = layer.iter().filter_map(|part| hanging.get(at(*part))).flatten();
            let start = order.len();
            order.extend(here.copied());
            let reached = order.iter().skip(start);
            layer = reached.filter_map(|joint| self.joints.get(at(*joint))).map(|joint| joint.child).collect();
            if layer.is_empty() {
                return Ok(order);
            }
        }
        Err(TreeError::TooMany { what: "joints between the root and a part", most: DEPTH_MAX })
    }
}

/// The index the next of a list gets.
fn next<T, Of>(list: &[T], what: &'static str) -> Result<Index<Of, u16>, TreeError> {
    let too_many = TreeError::TooMany { what, most: PARTS_MAX };
    match u16::try_from(list.len()) {
        Ok(there) if there < PARTS_MAX => Ok(Index::new(there)),
        _ => Err(too_many),
    }
}

fn no_name_twice<'a>(names: impl Iterator<Item = &'a str>) -> Result<(), TreeError> {
    let mut seen = HashSet::new();
    for name in names {
        if !seen.insert(name) {
            return Err(TreeError::Twice { name: file_path::told(name) });
        }
    }
    Ok(())
}
