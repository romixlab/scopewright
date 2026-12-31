//! What is no tree is refused.

use crate::{angle, continuous, joint, length, part};
use sw_robot::{Axis, Builder, DEPTH_MAX, Follow, Joint, JointIndex, Kind, PARTS_MAX, Part, PartIndex, TreeError};

/// A robot of parts `0`, `1`, ... and these joints from part to part.
fn built(parts: u16, joints: &[(u16, u16)]) -> Result<sw_robot::Robot, TreeError> {
    let mut robot = Builder::new(None);
    for number in 0..parts {
        robot.part(part(&format!("p{number}")))?;
    }
    for (parent, child) in joints {
        robot.joint(Joint::new(PartIndex::new(*parent), PartIndex::new(*child), Kind::Fixed))?;
    }
    robot.finish()
}

#[test]
fn a_tree_in_any_order_is_a_robot() {
    let robot = built(4, &[(2, 3), (1, 2), (1, 0)]).expect("a tree");
    assert_eq!(robot.root(), PartIndex::new(1));
    assert_eq!(robot.parts().len(), 4);
}

#[test]
fn what_is_no_tree_is_refused_with_the_part() {
    let p = |number: u16| format!("p{number}");
    assert_eq!(built(0, &[]), Err(TreeError::Empty));
    assert_eq!(built(2, &[]), Err(TreeError::TwoRoots { first: p(0), other: p(1) }));
    assert_eq!(built(3, &[(0, 2), (1, 2)]), Err(TreeError::TwoJoints { part: p(2) }));
    assert_eq!(built(2, &[(0, 1), (1, 0)]), Err(TreeError::Loop { part: p(0) }));
    assert_eq!(built(1, &[(0, 0)]), Err(TreeError::Loop { part: p(0) }));
    // a root beside a ring
    assert_eq!(built(3, &[(1, 2), (2, 1)]), Err(TreeError::Loop { part: p(2) }));
    assert_eq!(built(1, &[(0, 7)]), Err(TreeError::Unknown { joint: "0".to_owned() }));
}

#[test]
fn a_tree_has_limits() {
    let deep = |joints: u16| built(joints + 1, &(0..joints).map(|number| (number, number + 1)).collect::<Vec<_>>());
    assert!(deep(DEPTH_MAX).is_ok());
    assert!(matches!(deep(DEPTH_MAX + 1), Err(TreeError::TooMany { most: DEPTH_MAX, .. })));
    let mut robot = Builder::new(None);
    for _ in 0..PARTS_MAX {
        robot.part(Part::default()).expect("a part");
    }
    assert!(matches!(robot.part(Part::default()), Err(TreeError::TooMany { most: PARTS_MAX, .. })));
}

#[test]
fn a_name_stands_for_one_thing() {
    let mut robot = Builder::new(None);
    robot.part(part("a")).expect("a part");
    robot.part(part("a")).expect("a part");
    assert_eq!(robot.finish(), Err(TreeError::Twice { name: "a".to_owned() }));
}

/// A robot with joints about Z that follow these.
fn following(follows: &[Option<Follow>]) -> Result<sw_robot::Robot, TreeError> {
    let mut robot = Builder::new(None);
    let root = robot.part(part("root"))?;
    for (number, follows) in follows.iter().enumerate() {
        let child = robot.part(Part::default())?;
        let kind = if number == 0 { Kind::Free } else { continuous(Axis::Z) };
        let joint = joint(&format!("j{number}"), (root, child), kind);
        robot.joint(Joint { follows: *follows, ..joint })?;
    }
    robot.finish()
}

#[test]
fn a_joint_cannot_follow_itself_or_what_has_no_number() {
    let follow = |leader| Some(Follow { leader: JointIndex::new(leader), factor: 1.0, offset: angle(0.0) });
    let refused = |joint: &str| Err(TreeError::BadFollow { joint: joint.to_owned() });
    assert!(following(&[None, None, follow(1)]).is_ok());
    assert_eq!(following(&[None, follow(1)]), refused("j1"));
    assert_eq!(following(&[None, follow(2), follow(1)]), refused("j1"));
    assert_eq!(following(&[None, follow(0)]), refused("j1"));
    let of_a_slide = Follow { leader: JointIndex::new(1), factor: 1.0, offset: length(0.0) };
    assert_eq!(following(&[None, None, Some(of_a_slide)]), Err(TreeError::BadNumber { joint: "j2".to_owned() }));
}
