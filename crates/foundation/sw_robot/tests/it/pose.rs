//! Poses. The numbers come from a Python program that multiplies 4 by 4 matrices, with each turn written by the formula
//! of Rodrigues; it shares nothing with the quaternions here.

use crate::{angle, assert_place, continuous, joint, length, metres, part, position, radians, turning};
use sw_robot::{
    Axis, Builder, Follow, Joint, JointIndex, JointState, JointValue, Kind, Part, Place, Placed, Robot, SlideMost, Span, Turn, ValueError,
};

/// base, a joint about Z at 0.3 m, an upper arm, a joint about a slanted axis, a forearm, and a slide of 0.2 m.
fn arm() -> Robot {
    let mut arm = Builder::new(Some("arm".to_owned()));
    let base = arm.part(part("base")).expect("a part");
    let upper = arm.part(part("upper")).expect("a part");
    let fore = arm.part(part("fore")).expect("a part");
    let slide = arm.part(part("slide")).expect("a part");
    // the last joint first: the order of a file means nothing
    let kind = Kind::Sliding {
        axis: Axis::new([0.0, 3.0, 0.0]).expect("an axis"),
        range: Some(Span { from: metres(0.0), to: metres(0.2) }),
        most: SlideMost::default(),
    };
    let mut slider = joint("slider", (fore, slide), kind);
    slider.origin = place([0.35, 0.0, 0.02], [0.0, 0.5, 0.0]);
    arm.joint(slider).expect("a joint");
    let mut elbow = joint("elbow", (upper, fore), continuous(Axis::new([1.0, 2.0, -2.0]).expect("an axis")));
    elbow.origin = place([0.4, 0.05, 0.0], [1.2, 0.0, 0.3]);
    arm.joint(elbow).expect("a joint");
    let mut shoulder = joint("shoulder", (base, upper), turning(Axis::Z, -1.0, 1.0));
    shoulder.origin = place([0.0, 0.0, 0.3], [0.1, -0.2, 0.7]);
    arm.joint(shoulder).expect("a joint");
    arm.finish().expect("an arm")
}

fn place(at: [f64; 3], turn: [f64; 3]) -> Place {
    Place { at: position(at), turn: Turn::roll_pitch_yaw(turn.map(radians)) }
}

fn index(robot: &Robot, name: &str) -> JointIndex {
    robot.joint(name).expect("a joint of the arm")
}

fn placed(robot: &Robot, values: &[(&str, JointValue)], part: &str) -> Placed {
    let values: Vec<_> = values.iter().map(|(name, value)| (index(robot, name), *value)).collect();
    let part = robot.part(part).expect("a part of the arm");
    robot.pose(&values).expect("a pose").part(part).expect("its place")
}

fn known(robot: &Robot, values: &[(&str, JointValue)], part: &str) -> Place {
    match placed(robot, values, part) {
        Placed::Known(place) => place,
        unknown @ Placed::Unknown { .. } => panic!("{part} is {unknown:?}"),
    }
}

#[test]
fn every_part_is_where_the_matrices_say() {
    let arm = arm();
    let values = [("shoulder", angle(0.6)), ("elbow", angle(-1.1)), ("slider", length(0.12))];
    assert_eq!(known(&arm, &values, "base"), Place::default());
    assert_place(
        known(&arm, &values, "upper"),
        [0.0, 0.0, 0.3],
        [0.248167585655, 0.943587543937, 0.219215410858],
        [-0.08687711222, -0.203703707177, 0.975170327202],
    );
    assert_place(
        known(&arm, &values, "fore"),
        [0.051026355971, 0.390487540952, 0.386114989156],
        [0.082875313427, 0.337887574869, 0.937530623059],
        [0.63441325075, -0.743399515356, 0.211841893501],
    );
    assert_place(
        known(&arm, &values, "slide"),
        [0.000496354149, 0.424613155418, 0.751603923808],
        [-0.231423984564, 0.652928956632, 0.721198112144],
        [0.596482547667, -0.490402518624, 0.635384875533],
    );
}

#[test]
fn a_value_beyond_a_limit_is_kept_and_marked() {
    let arm = arm();
    let pose = arm
        .pose(&[(index(&arm, "shoulder"), angle(1.5)), (index(&arm, "slider"), length(-0.25))])
        .expect("a pose");
    assert_eq!(pose.joint(index(&arm, "shoulder")), Some(JointState::Beyond { value: angle(1.5), by: angle(0.5) }));
    assert_eq!(
        pose.joint(index(&arm, "slider")),
        Some(JointState::Beyond { value: length(-0.25), by: length(-0.25) })
    );
    // 1.5 rad about Z, not the limit of 1.0
    let mut plain = Builder::new(None);
    let ends = (plain.part(part("a")).expect("a part"), plain.part(part("b")).expect("a part"));
    plain.joint(joint("j", ends, turning(Axis::Z, -1.0, 1.0))).expect("a joint");
    let plain = plain.finish().expect("a robot");
    assert_place(
        known(&plain, &[("j", angle(1.5))], "b"),
        [0.0; 3],
        [0.070737201668, 0.997494986604, 0.0],
        [0.0, 0.0, 1.0],
    );
}

#[test]
fn a_limit_itself_is_within() {
    let arm = arm();
    let pose = arm
        .pose(&[(index(&arm, "shoulder"), angle(1.0)), (index(&arm, "slider"), length(0.0))])
        .expect("a pose");
    assert_eq!(pose.joint(index(&arm, "shoulder")), Some(JointState::Within(angle(1.0))));
    assert_eq!(pose.joint(index(&arm, "slider")), Some(JointState::Within(length(0.0))));
}

#[test]
fn a_joint_without_a_value_is_told_and_never_at_zero() {
    let arm = arm();
    let values = [("shoulder", angle(0.6)), ("slider", length(0.12))];
    assert!(matches!(placed(&arm, &values, "upper"), Placed::Known(_)));
    let elbow = index(&arm, "elbow");
    for part in ["fore", "slide"] {
        assert!(matches!(placed(&arm, &values, part), Placed::Unknown { joint, .. } if joint == elbow), "{part}");
    }
    // where two are missing, the one nearer to the root is named
    let shoulder = index(&arm, "shoulder");
    assert!(matches!(placed(&arm, &[], "slide"), Placed::Unknown { joint, .. } if joint == shoulder));
    let pose = arm.pose(&[]).expect("a pose");
    assert!(pose.joints().iter().all(|state| *state == JointState::Missing));
}

#[test]
fn an_absurd_value_places_nothing() {
    let arm = arm();
    for number in [f64::INFINITY, 1e10] {
        let pose = arm.pose(&[(index(&arm, "shoulder"), angle(number))]).expect("a pose");
        assert_eq!(pose.joint(index(&arm, "shoulder")), Some(JointState::Absurd));
        let upper = pose.part(arm.part("upper").expect("a part"));
        assert!(matches!(upper, Some(Placed::Unknown { .. })), "{upper:?}");
    }
}

#[test]
fn a_value_of_another_kind_or_joint_is_refused() {
    let arm = arm();
    let shoulder = index(&arm, "shoulder");
    assert_eq!(arm.pose(&[(shoulder, length(0.1))]), Err(ValueError::WrongKind(shoulder)));
    assert_eq!(arm.pose(&[(JointIndex::new(3), angle(0.1))]), Err(ValueError::NoJoint(JointIndex::new(3))));
}

/// A leader about Z, a finger that slides 0.02 m per radian from 0.01 m, and one that follows the finger.
fn gripper() -> Robot {
    let mut gripper = Builder::new(None);
    let palm = gripper.part(part("palm")).expect("a part");
    let mut add = |name: &str, kind, follows| {
        let child = gripper.part(part(name)).expect("a part");
        let joint = Joint { follows, ..joint(name, (palm, child), kind) };
        gripper.joint(joint).expect("a joint")
    };
    let slide = Kind::Sliding { axis: Axis::X, range: None, most: SlideMost::default() };
    let lead = add("lead", continuous(Axis::Z), None);
    let left = add("left", slide, Some(Follow { leader: lead, factor: 0.02, offset: length(0.01) }));
    add("right", slide, Some(Follow { leader: left, factor: -1.0, offset: length(0.5) }));
    gripper.finish().expect("a gripper")
}

#[test]
fn a_joint_follows_another_and_a_follower_too() {
    let gripper = gripper();
    let x = |name| known(&gripper, &[("lead", angle(2.0))], name).at.x.get();
    // 0.02 * 2 + 0.01, and 0.5 less that
    assert!((x("left") - 0.05).abs() < 1e-12);
    assert!((x("right") - 0.45).abs() < 1e-12);
    // a measured finger counts more than what its leader would make of it
    let measured = known(&gripper, &[("lead", angle(2.0)), ("left", length(0.03))], "left");
    assert!((measured.at.x.get() - 0.03).abs() < 1e-12);
    // without the leader nobody knows
    assert!(matches!(placed(&gripper, &[], "right"), Placed::Unknown { .. }));
}

#[test]
fn a_joint_turns_about_its_anchor_from_where_it_rests() {
    let mut robot = Builder::new(None);
    let ends = (robot.part(Part::default()).expect("a part"), robot.part(part("door")).expect("a part"));
    let mut hinge = joint("hinge", ends, continuous(Axis::Y));
    hinge.origin.at = position([1.0, 2.0, 3.0]);
    hinge.anchor = position([0.1, 0.0, 0.2]);
    hinge.rest = Some(angle(0.25));
    robot.joint(hinge).expect("a joint");
    let robot = robot.finish().expect("a robot");
    assert_place(
        known(&robot, &[("hinge", angle(0.9))], "door"),
        [0.899354338998, 2.0, 3.101301880864],
        [0.796083798549, 0.0, -0.605186405736],
        [0.605186405736, 0.0, 0.796083798549],
    );
    let Placed::Unknown { drawn, .. } = placed(&robot, &[], "door") else {
        panic!("no value, and yet known");
    };
    assert_place(drawn, [1.0, 2.0, 3.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
}

#[test]
fn ball_and_free_joints_take_a_turn_and_a_place() {
    let mut robot = Builder::new(None);
    let world = robot.part(part("world")).expect("a part");
    let body = robot.part(part("body")).expect("a part");
    let head = robot.part(part("head")).expect("a part");
    let mut free = joint("free", (world, body), Kind::Free);
    free.rest = Some(JointValue::Place(place([0.0, 0.0, 2.0], [0.0; 3])));
    robot.joint(free).expect("a joint");
    let mut neck = joint("neck", (body, head), Kind::Ball { most: Some(radians(0.5)) });
    neck.origin.at = position([0.0, 0.0, 1.0]);
    robot.joint(neck).expect("a joint");
    let robot = robot.finish().expect("a robot");

    let quarter = Turn::about(Axis::X, radians(std::f64::consts::FRAC_PI_2));
    let lying = JointValue::Place(Place { at: position([5.0, 0.0, 0.0]), turn: quarter });
    let nod = JointValue::Turn(quarter);
    // lying on its back the head is 1 m along -Y, and the nod turns it on to half a turn
    assert_place(
        known(&robot, &[("free", lying), ("neck", nod)], "head"),
        [5.0, -1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, -1.0],
    );
    let pose = robot.pose(&[(index(&robot, "neck"), nod)]).expect("a pose");
    let Some(JointState::Beyond { by: JointValue::Angle(by), .. }) = pose.joint(index(&robot, "neck")) else {
        panic!("a quarter turn is within 0.5 rad");
    };
    assert!((by.get() - (std::f64::consts::FRAC_PI_2 - 0.5)).abs() < 1e-12);
    let Some(Placed::Unknown { drawn, .. }) = pose.part(body) else {
        panic!("a free body without a value, and yet known");
    };
    assert_eq!(drawn.at, position([0.0, 0.0, 2.0]));
}
