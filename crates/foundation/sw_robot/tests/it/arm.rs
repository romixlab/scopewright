//! One made-up arm as URDF, MJCF and SDF: all three give the same robot. Its poses are worked out by hand.

use crate::urdf::path;
use crate::{angle, assert_place, length};
use std::f64::consts::FRAC_PI_2;
use sw_robot::{Kind, MemoryFolder, Placed, Robot, read};

/// Angles in radians, each joint seen from the part it hangs on.
const URDF: &str = r#"<robot name="arm">
<link name="base"/><link name="upper"/><link name="fore"/><link name="tip"/>
<joint name="shoulder" type="revolute"><origin xyz="0 0 0.5" rpy="0 0 1.5707963267948966"/>
  <parent link="base"/><child link="upper"/><axis xyz="0 1 0"/><limit lower="-1.7453292519943295" upper="1.7453292519943295"/></joint>
<joint name="elbow" type="revolute"><origin xyz="0 0 1" rpy="1.5707963267948966 0 0"/>
  <parent link="upper"/><child link="fore"/><axis xyz="0 0 1"/><limit lower="0" upper="3.141592653589793"/></joint>
<joint name="reach" type="prismatic"><origin xyz="0 0.2 0"/>
  <parent link="fore"/><child link="tip"/><axis xyz="1 0 0"/><limit lower="0" upper="0.3"/></joint>
</robot>"#;

/// Angles in degrees, bodies in each other, and what the joints share in classes.
const MJCF: &str = r#"<mujoco model="arm">
<default><joint type="hinge"/><default class="turns"><joint axis="0 1 0" range="-100 100"/>
  <default class="bends"><joint axis="0 0 1" range="0 180"/></default></default>
  <default class="slides"><joint type="slide" axis="1 0 0" range="0 0.3"/></default></default>
<worldbody><body name="base">
  <body name="upper" pos="0 0 0.5" euler="0 0 90"><joint name="shoulder" class="turns"/>
    <body name="fore" pos="0 0 1" euler="90 0 0"><joint name="elbow" class="bends"/>
      <body name="tip" pos="0 0.2 0"><joint name="reach" class="slides"/></body></body></body>
</body></worldbody></mujoco>"#;

/// Places seen from the model, from another link and from a frame; angles in radians and in degrees.
const SDF: &str = r#"<sdf version="1.9"><model name="arm">
<link name="base"/>
<link name="upper"><pose>0 0 0.5 0 0 1.5707963267948966</pose></link>
<frame name="bend" attached_to="upper"><pose degrees="true">0 0 1 90 0 0</pose></frame>
<link name="fore"><pose relative_to="bend"/></link>
<link name="tip"><pose>0 0 1.7 1.5707963267948966 0 1.5707963267948966</pose></link>
<joint name="shoulder" type="revolute"><parent>base</parent><child>upper</child>
  <axis><xyz expressed_in="__model__">-1 0 0</xyz><limit><lower>-1.7453292519943295</lower><upper>1.7453292519943295</upper></limit></axis></joint>
<joint name="elbow" type="revolute"><parent>upper</parent><child>fore</child>
  <axis><xyz>0 0 1</xyz><limit><lower>0</lower><upper>3.141592653589793</upper></limit></axis></joint>
<joint name="reach" type="prismatic"><parent>fore</parent><child>tip</child>
  <axis><xyz>1 0 0</xyz><limit><lower>0</lower><upper>0.3</upper></limit></axis></joint>
</model></sdf>"#;

/// The arm from each of its files, with the name of the file.
fn arms() -> impl Iterator<Item = (&'static str, Robot)> {
    [("arm.urdf", URDF), ("arm.xml", MJCF), ("arm.sdf", SDF)].into_iter().map(|(name, text)| {
        let mut folder = MemoryFolder::new(None);
        folder.put(path(name), text.as_bytes().to_vec());
        let reading = read(&folder, &path(name)).unwrap_or_else(|error| panic!("{error}"));
        assert!(reading.notes.list.is_empty(), "{name}: {:?}", reading.notes);
        (name, reading.robot)
    })
}

/// Fails unless each part is at these places, with these values of the shoulder, the elbow and the reach.
fn assert_arm(values: [f64; 3], wanted: [(&str, [[f64; 3]; 3]); 4]) {
    let [shoulder, elbow, reach] = values;
    for (file, robot) in arms() {
        let joint = |name| robot.joint(name).expect(name);
        let values = [
            (joint("shoulder"), angle(shoulder)),
            (joint("elbow"), angle(elbow)),
            (joint("reach"), length(reach)),
        ];
        let pose = robot.pose(&values).expect("a pose");
        for (part, [at, x_axis, z_axis]) in wanted {
            match pose.part(robot.part(part).expect(part)) {
                Some(Placed::Known(place)) => assert_place(place, at, x_axis, z_axis),
                other => panic!("{part} of {file} is not known: {other:?}"),
            }
        }
    }
}

const BASE: (&str, [[f64; 3]; 3]) = ("base", [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);

#[test]
fn an_arm_that_has_not_moved_is_the_same_in_every_format() {
    assert_arm(
        [0.0; 3],
        [
            BASE,
            ("upper", [[0.0, 0.0, 0.5], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]),
            ("fore", [[0.0, 0.0, 1.5], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]]),
            ("tip", [[0.0, 0.0, 1.7], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]]),
        ],
    );
}

#[test]
fn an_arm_that_has_moved_is_the_same_in_every_format() {
    // the shoulder lays the upper arm down along Y, and the elbow turns the fore arm's Y up
    assert_arm(
        [FRAC_PI_2, FRAC_PI_2, 0.1],
        [
            BASE,
            ("upper", [[0.0, 0.0, 0.5], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]]),
            ("fore", [[0.0, 1.0, 0.5], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]]),
            ("tip", [[0.0, 1.1, 0.7], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]]),
        ],
    );
}

#[test]
fn the_limits_of_an_arm_are_the_same_in_every_format() {
    for (file, robot) in arms() {
        for (name, wanted) in [
            ("shoulder", [-1.7453292519943295, 1.7453292519943295]),
            ("elbow", [0.0, std::f64::consts::PI]),
            ("reach", [0.0, 0.3]),
        ] {
            let range = match robot.joints()[usize::from(robot.joint(name).expect(name).get())].kind {
                Kind::Turning { range, .. } => [range.from.get(), range.to.get()],
                Kind::Sliding { range: Some(range), .. } => [range.from.get(), range.to.get()],
                other => panic!("{name} of {file} has no limits: {other:?}"),
            };
            let is_near = range.iter().zip(wanted).all(|(there, wanted)| (there - wanted).abs() < 1e-12);
            assert!(is_near, "{name} of {file}: {range:?} is not {wanted:?}");
        }
    }
}
