//! SDF models made up here: frames, joints and shapes. The places are worked out by hand.

use crate::urdf::path;
use crate::{angle, assert_place, length, position};
use std::f64::consts::{FRAC_PI_2, PI};
use sw_robot::{
    Axis, Follow, Form, Joint, JointValue, Kind, MemoryFolder, Place, Placed, Reading, Robot, RobotError, Role, TreeError, What, Why, read,
};

const X: [f64; 3] = [1.0, 0.0, 0.0];
const Y: [f64; 3] = [0.0, 1.0, 0.0];
const Z: [f64; 3] = [0.0, 0.0, 1.0];

/// Reads the file `robot.sdf` from a folder `lab` that has one mesh.
pub fn sdf(text: &str) -> Result<Reading, RobotError> {
    let mut folder = MemoryFolder::new(Some("lab".to_owned()));
    folder.put(path("robot.sdf"), text.as_bytes().to_vec());
    folder.put(path("shapes/shell.stl"), Vec::new());
    read(&folder, &path("robot.sdf"))
}

/// A model with this in it, in a file of this version.
fn of_version(version: &str, inside: &str) -> Result<Reading, RobotError> {
    sdf(&format!("<sdf version='{version}'><model name='m'>{inside}</model></sdf>"))
}

fn model(inside: &str) -> Robot {
    of_version("1.9", inside).unwrap_or_else(|error| panic!("{error} in {inside}")).robot
}

fn refused(inside: &str) -> Why {
    of_version("1.9", inside).expect_err(inside).why
}

/// A joint `j` between the links `a` and `b`.
fn joined(kind: &str, inside: &str) -> String {
    format!("<joint name='j' type='{kind}'><parent>a</parent><child>b</child>{inside}</joint>")
}

pub fn joint<'a>(robot: &'a Robot, name: &str) -> &'a Joint {
    &robot.joints()[usize::from(robot.joint(name).expect(name).get())]
}

/// Where the file draws a part, seen from the root.
pub fn drawn(robot: &Robot, part: &str) -> Place {
    posed(robot, part, &[])
}

/// Where a part is with these values of joints.
fn posed(robot: &Robot, part: &str, values: &[(&str, JointValue)]) -> Place {
    let values: Vec<_> = values.iter().map(|(name, value)| (robot.joint(name).expect(name), *value)).collect();
    let pose = robot.pose(&values).expect("a pose");
    match pose.part(robot.part(part).expect(part)).expect(part) {
        Placed::Known(place) | Placed::Unknown { drawn: place, .. } => place,
    }
}

pub fn told(reading: &Reading) -> Vec<String> {
    reading.notes.list.iter().map(|note| note.what.to_string()).collect()
}

/// `count` names of what `one` makes.
fn many(count: usize, one: impl Fn(usize) -> String) -> String {
    (0..count).map(one).collect()
}

#[test]
fn a_pose_is_seen_from_the_frame_it_names() {
    // two links that nothing holds stand in the world, so all places are those of the world
    let robot = model(
        "<pose>1 0 0 0 0 0</pose>
        <link name='b'><pose relative_to='f'>0 1 0 0 0 0</pose></link>
        <frame name='f' attached_to='a'><pose>1 0 0 0 0 0</pose></frame>
        <link name='a'><pose degrees='true'>1 2 3 0 0 90</pose></link>
        <model name='in'><pose>0 0 5 0 0 0</pose>
          <link name='c'><pose>0 0 1 0 0 0</pose></link></model>
        <link name='d'><pose relative_to='in::c'>0 1 0 0 0 0</pose></link>
        <link name='e'><pose relative_to='in::__model__'/></link>
        <link name='g'><pose relative_to='j'/></link>
        <joint name='j' type='fixed'><pose>0 0 1 0 0 0</pose><parent>a</parent><child>b</child></joint>",
    );
    assert_place(drawn(&robot, "a"), [2.0, 2.0, 3.0], Y, Z);
    assert_place(drawn(&robot, "b"), [1.0, 3.0, 3.0], Y, Z);
    assert_place(drawn(&robot, "in::c"), [1.0, 0.0, 6.0], X, Z);
    assert_place(drawn(&robot, "d"), [1.0, 1.0, 6.0], X, Z);
    assert_place(drawn(&robot, "e"), [1.0, 0.0, 5.0], X, Z);
    assert_place(drawn(&robot, "g"), [1.0, 3.0, 4.0], Y, Z);
}

#[test]
fn a_turn_is_read_in_every_way_a_file_writes_it() {
    let half = std::f64::consts::FRAC_1_SQRT_2;
    for pose in [
        format!("<pose>1 2 3 0 0 {FRAC_PI_2}</pose>"),
        "<pose degrees='true'>1 2 3 0 0 90</pose>".to_owned(),
        "<pose rotation_format='euler_rpy' degrees='1'>1 2 3 0 0 90</pose>".to_owned(),
        format!("<pose rotation_format='quat_xyzw'>1 2 3 0 0 {half} {half}</pose>"),
    ] {
        let robot = model(&format!("<link name='a'>{pose}</link><link name='b'/>"));
        assert_place(drawn(&robot, "a"), [1.0, 2.0, 3.0], Y, Z);
    }
}

#[test]
fn a_model_may_be_placed_by_a_frame_in_it() {
    let text = "<sdf version='1.9'><model name='m' placement_frame='grip'><pose>0 0 2 0 0 0</pose>
        <link name='a'/><link name='b'/><frame name='grip'><pose>0 0 0.5 0 0 0</pose></frame></model></sdf>";
    assert_place(drawn(&sdf(text).expect("a robot").robot, "a"), [0.0, 0.0, 1.5], X, Z);
}

#[test]
fn a_frame_of_the_world_places_the_robot() {
    // the frame h belongs to a model that is not read, and nothing here needs it
    let text = "<sdf version='1.9'><world name='w'><frame name='h' attached_to='other::link'/>
        <frame name='g'><pose>0 2 0 0 0 0</pose></frame><frame name='f' attached_to='g'><pose>1 0 0 0 0 0</pose></frame>
        <model name='m'><pose relative_to='f'>0 0 3 0 0 0</pose><link name='a'/><link name='b'/></model></world></sdf>";
    assert_place(drawn(&sdf(text).expect("a robot").robot, "a"), [1.0, 2.0, 3.0], X, Z);
}

#[test]
fn the_axis_is_seen_from_the_frame_its_version_says() {
    let links = "<link name='a'/><link name='b'><pose>0 0 0 0 0 1.5707963267948966</pose></link>";
    let (of_child, of_model) = (X, [0.0, -1.0, 0.0]);
    for (version, axis, wanted) in [
        ("1.4", "<xyz>1 0 0</xyz>", of_model),
        ("1.5", "<xyz>1 0 0</xyz>", of_child),
        ("1.6", "<xyz>1 0 0</xyz><use_parent_model_frame>1</use_parent_model_frame>", of_model),
        ("1.6", "<xyz>1 0 0</xyz><use_parent_model_frame>false</use_parent_model_frame>", of_child),
        ("1.7", "<xyz>1 0 0</xyz>", of_child),
        ("1.12", "<xyz expressed_in='__model__'>1 0 0</xyz>", of_model),
        ("1.12", "", Z),
    ] {
        let joint_of = joined("continuous", &format!("<axis>{axis}</axis>"));
        let robot = of_version(version, &format!("{links}{joint_of}")).expect(version).robot;
        let Kind::Continuous { axis: there, .. } = joint(&robot, "j").kind else {
            panic!("another kind of joint")
        };
        let is_near = there.direction().iter().zip(wanted).all(|(there, wanted)| (there - wanted).abs() < 1e-12);
        assert!(is_near, "{there:?} is not {wanted:?} in {version} with {axis}");
    }
}

#[test]
fn a_joint_turns_about_its_own_place() {
    let links = "<link name='a'/><link name='b'><pose>0 0 2 0 0 0</pose></link>";
    let joint = joined("revolute", "<pose>0 0 1 0 0 0</pose><axis><xyz>0 1 0</xyz></axis>");
    let robot = model(&format!("{links}{joint}"));
    assert_place(drawn(&robot, "b"), [0.0, 0.0, 2.0], X, Z);
    let turned = posed(&robot, "b", &[("j", angle(FRAC_PI_2))]);
    assert_place(turned, [-1.0, 0.0, 3.0], [0.0, 0.0, -1.0], X);
}

#[test]
fn a_joint_with_two_axes_is_two_joints() {
    let links = "<link name='a'/><link name='b'><pose>0 0 1 0 0 0</pose></link>";
    for kind in ["universal", "revolute2"] {
        let joint = joined(kind, "<axis><xyz>1 0 0</xyz></axis><axis2><xyz>0 1 0</xyz></axis2>");
        let robot = model(&format!("{links}{joint}"));
        assert_eq!((robot.parts().len(), robot.joints().len()), (3, 2));
        let turned = posed(&robot, "b", &[("j", angle(FRAC_PI_2)), ("j::axis2", angle(FRAC_PI_2))]);
        assert_place(turned, Z, Y, X);
    }
}

#[test]
fn a_screw_goes_forward_as_it_turns() {
    // half a turn: half the way of a whole one, or the angle by the radians for each metre, the other way round
    for (pitch, z) in [
        ("<screw_thread_pitch>0.5</screw_thread_pitch>", 0.25),
        ("<thread_pitch>2</thread_pitch>", -FRAC_PI_2),
    ] {
        let joint = joined("screw", &format!("{pitch}<axis><xyz>0 0 1</xyz></axis>"));
        let robot = model(&format!("<link name='a'/><link name='b'/>{joint}"));
        let turned = posed(&robot, "b", &[("j", angle(PI))]);
        assert_place(turned, [0.0, 0.0, z], [-1.0, 0.0, 0.0], Z);
    }
}

#[test]
fn a_joint_follows_another_or_its_second_axis() {
    let mimic = |axis: &str| {
        format!(
            "<link name='a'/><link name='b'/><link name='c'/>{}
            <joint name='k' type='prismatic'><parent>b</parent><child>c</child><axis><xyz>0 0 1</xyz>
            <mimic joint='j' {axis}><multiplier>2</multiplier><offset>0.1</offset><reference>0.2</reference></mimic></axis></joint>",
            joined("universal", "<axis><xyz>1 0 0</xyz></axis><axis2><xyz>0 1 0</xyz></axis2>"),
        )
    };
    for (axis, leader) in [("", "j"), ("axis='axis'", "j"), ("axis='axis2'", "j::axis2")] {
        let robot = model(&mimic(axis));
        let Some(Follow { leader: there, factor, offset }) = joint(&robot, "k").follows else {
            panic!("it follows none")
        };
        assert_eq!((Some(there), factor), (robot.joint(leader), 2.0));
        let JointValue::Length(offset) = offset else {
            panic!("no length: {offset:?}")
        };
        // 2 times 0.2 less than the offset of the file
        assert!((offset.get() + 0.3).abs() < 1e-12, "{offset:?}");
    }
    assert!(matches!(refused(&mimic("axis='axis3'")), Why::Bad { what: "axis", .. }));
}

#[test]
fn limits_may_end_a_joint_on_one_side() {
    let range = |limit: &str| {
        let axis = format!("<axis><xyz>0 0 1</xyz><limit>{limit}</limit></axis>");
        let inside = format!("<link name='a'/><link name='b'/>{}", joined("revolute", &axis));
        let reading = of_version("1.9", &inside).expect(limit);
        let range = match reading.robot.joints()[0].kind {
            Kind::Turning { range, .. } => Some([range.from.get(), range.to.get()]),
            _ => None,
        };
        (range, reading.notes.list.len())
    };
    assert_eq!(range("<lower>-1</lower><upper>2</upper>"), (Some([-1.0, 2.0]), 0));
    assert_eq!(range("<lower>-1</lower>"), (Some([-1.0, f64::INFINITY]), 0));
    assert_eq!(range("<lower>-1e16</lower><upper>2</upper>"), (Some([f64::NEG_INFINITY, 2.0]), 0));
    assert_eq!(range("<lower>-inf</lower><upper>inf</upper>"), (None, 0));
    assert_eq!(range(""), (None, 0));
    // the wrong way round is told
    assert_eq!(range("<lower>1</lower><upper>-1</upper>"), (None, 1));
}

#[test]
fn a_robot_stands_in_the_world_where_the_file_says_so() {
    let robot = model(
        "<static>false</static><link name='a'><pose>0 0 1 0 0 0</pose></link>
        <joint name='j' type='revolute'><parent>world</parent><child>a</child></joint>",
    );
    assert_eq!(robot.parts()[usize::from(robot.root().get())].name.as_deref(), Some("world"));
    assert_place(drawn(&robot, "a"), Z, X, Z);

    let loose = |is_static| {
        let robot = model(&format!(
            "<static>{is_static}</static><link name='a'/><link name='b'><pose>1 0 0 0 0 0</pose></link>"
        ));
        assert_place(drawn(&robot, "b"), X, X, Z);
        robot.joints().iter().map(|joint| joint.kind).collect::<Vec<_>>()
    };
    assert_eq!(loose("false"), [Kind::Free, Kind::Free]);
    assert_eq!(loose("true"), [Kind::Fixed, Kind::Fixed]);
}

#[test]
fn a_closed_loop_is_shown_open_and_told() {
    let links = many(3, |at| format!("<link name='l{at}'/>"));
    let hinge = |from, to| format!("<joint name='j{from}' type='revolute'><parent>l{from}</parent><child>l{to}</child></joint>");
    let reading = of_version("1.9", &format!("{links}{}{}{}", hinge(0, 1), hinge(1, 2), hinge(2, 0))).expect("a robot");
    assert_eq!((reading.robot.parts().len(), reading.robot.joints().len()), (3, 2));
    assert_eq!(reading.notes.list[0].what, What::OpenLoop);
    // the third link hangs on two that nothing joins
    let two = format!("{links}{}{}", hinge(0, 2), hinge(1, 2));
    assert!(matches!(refused(&two), Why::Tree(TreeError::TwoJoints { part }) if part == "l2"));
}

#[test]
fn the_shapes_of_a_link_are_read() {
    let shape = |tag: &str, inside: &str| format!("<{tag} name='s'><pose>0 0 1 0 0 0</pose><geometry>{inside}</geometry></{tag}>");
    let reading = of_version(
        "1.9",
        &format!(
            "<link name='a'>{}{}{}{}{}{}{}{}{}{}{}<inertial/></link>",
            shape("visual", "<box><size>1 2 3</size></box>"),
            shape("collision", "<sphere><radius>2</radius></sphere>"),
            shape("visual", "<cylinder><radius>1</radius><length>4</length></cylinder>"),
            shape("visual", "<capsule><radius>1</radius><length>4</length></capsule>"),
            shape("visual", "<ellipsoid><radii>1 2 3</radii></ellipsoid>"),
            shape("collision", "<plane><normal>1 0 0</normal><size>5 5</size></plane>"),
            shape("visual", "<mesh><uri>model://lab/shapes/shell.stl</uri><scale>1 1 -1</scale></mesh>"),
            shape("visual", "<mesh><uri>shapes/shell.stl</uri><submesh><name>lid</name></submesh></mesh>"),
            shape("visual", "<mesh><uri>shapes/none.stl</uri></mesh>"),
            shape("visual", "<cone><radius>1</radius><length>1</length></cone>"),
            shape("collision", "<empty/>"),
        ),
    )
    .expect("a robot");
    let shapes = &reading.robot.parts()[0].shapes;
    let [one, two, three, four] = [1.0, 2.0, 3.0, 4.0].map(crate::metres);
    let wanted = [
        (Role::Seen, Form::Box { sides: [one, two, three] }),
        (Role::Touched, Form::Sphere { radius: two }),
        (Role::Seen, Form::Cylinder { radius: one, length: four }),
        (Role::Seen, Form::Capsule { radius: one, length: four }),
        (Role::Seen, Form::Ellipsoid { radii: [one, two, three] }),
        (Role::Touched, Form::Plane { sides: [None, None] }),
        (Role::Seen, Form::Mesh { path: path("shapes/shell.stl"), scale: [1.0, 1.0, -1.0] }),
    ];
    assert_eq!(shapes.len(), wanted.len());
    for (shape, (role, form)) in shapes.iter().zip(wanted) {
        assert_eq!((shape.role, &shape.form), (role, &form));
        assert_eq!(shape.place.at, position(Z));
    }
    // the plane looks along X
    assert_place(shapes[5].place, Z, [0.0, 0.0, -1.0], X);
    let mut notes = told(&reading);
    notes.sort();
    assert_eq!(
        notes,
        [
            "<cone> is not read",
            "<inertial> is not read",
            "a shape that is one part of a mesh is not used",
            "the mesh shapes/none.stl is not in the folder; its shape is left out",
        ]
    );
}

#[test]
fn a_shape_may_be_seen_from_another_frame() {
    let robot = model(
        "<frame name='f'><pose>0 0 3 0 0 0</pose></frame><link name='a'><pose>0 0 1 0 0 0</pose>
        <visual name='v'><pose relative_to='f'>1 0 0 0 0 0</pose><geometry><box><size>1 1 1</size></box></geometry></visual></link>",
    );
    assert_place(robot.parts()[0].shapes[0].place, [1.0, 0.0, 2.0], X, Z);
}

#[test]
fn what_changes_the_robot_and_is_not_read_is_refused() {
    for (inside, needs) in [
        (
            "<link name='a'/><link name='b'/><joint name='j' type='gearbox'><parent>a</parent><child>b</child></joint>",
            "gearbox",
        ),
        ("<link name='a'><pose frame='x'>0 0 0 0 0 0</pose></link>", "the frame \"x\" of a pose"),
        ("<include><uri>https://example.org/arm</uri></include>", "https://example.org/arm"),
        ("<include><uri>arm</uri></include>", "arm"),
    ] {
        match refused(inside) {
            Why::Needs { what } => assert!(what.contains(needs), "{what} does not name {needs}"),
            other => panic!("{inside}: {other:?}"),
        }
    }
    // one that says nothing changes nothing
    model("<link name='a'><pose frame=''>0 0 0 0 0 0</pose></link>");
}

#[test]
fn what_no_model_has_is_refused() {
    let two = "<link name='a'/><link name='b'/>";
    for (inside, wrong) in [
        ("<link name='a'><pose>0 0 0 0 0</pose></link>".to_owned(), "pose"),
        ("<link name='a'><pose>0 0 0 0 0 nan</pose></link>".to_owned(), "pose"),
        ("<link name='a'><pose>0 0 1e300 0 0 0</pose></link>".to_owned(), "pose"),
        ("<link name='a'><pose rotation_format='quat_xyzw'>0 0 0 0 0 0 0</pose></link>".to_owned(), "pose"),
        (
            "<link name='a'><pose rotation_format='other'>0 0 0 0 0 0</pose></link>".to_owned(),
            "rotation_format",
        ),
        ("<link name='a'><pose degrees='yes'>0 0 0 0 0 0</pose></link>".to_owned(), "degrees"),
        ("<link name='a'><pose relative_to='none'/></link>".to_owned(), "relative_to"),
        ("<link name='a'/><frame name='f' attached_to='none'/>".to_owned(), "attached_to"),
        ("<link name='a'/><static>maybe</static>".to_owned(), "static"),
        ("<link name='world'/>".to_owned(), "name"),
        (format!("{two}<frame name='a'/>"), "the name of a second thing"),
        (format!("{two}{}", joined("bent", "")), "type"),
        (format!("{two}{}", joined("revolute", "<axis><xyz>0 0 0</xyz></axis>")), "xyz"),
        (format!("{two}<joint name='j' type='ball'><parent>a</parent><child>none</child></joint>"), "child"),
        (format!("{two}<joint name='j' type='ball'><parent>a</parent><child>a</child></joint>"), "child"),
        (
            format!("{two}<model name='e'/><joint name='j' type='ball'><parent>e</parent><child>a</child></joint>"),
            "parent",
        ),
        (
            "<link name='a'><visual name='v'><geometry><sphere><radius>-1</radius></sphere></geometry></visual></link>".to_owned(),
            "radius",
        ),
        (
            "<link name='a'><pose relative_to='b'/></link><link name='b'><pose relative_to='a'/></link>".to_owned(),
            "a frame that leads back to itself",
        ),
        (
            "<link name='a'/><frame name='f' attached_to='g'><pose relative_to='a'/></frame>
            <frame name='g' attached_to='f'><pose relative_to='a'/></frame>"
                .to_owned(),
            "a frame that leads back to itself",
        ),
    ] {
        match refused(&inside) {
            Why::Bad { what, .. } => assert_eq!(what, wrong, "{inside}"),
            other => panic!("{inside}: {other:?}"),
        }
    }
    assert!(matches!(refused(""), Why::Tree(TreeError::Empty)));
    assert!(matches!(refused("<link name='a'><visual name='v'/></link>"), Why::Missing { what: "geometry" }));
}

#[test]
fn a_link_and_a_joint_shared_a_name_in_old_files() {
    let inside = "<joint name='a' type='fixed'><parent>a</parent><child>b</child></joint><link name='a'/><link name='b'/>";
    let robot = of_version("1.6", inside).expect("an old file").robot;
    assert_eq!((robot.parts().len(), robot.joints().len()), (2, 1));
    assert!(matches!(refused(inside), Why::Bad { what: "the name of a second thing", .. }));
}

#[test]
fn a_version_that_is_not_known_is_refused() {
    for version in ["1.3", "1.13", "2.0", "1", "1.-5", "one"] {
        let why = of_version(version, "<link name='a'/>").expect_err(version).why;
        assert!(matches!(why, Why::Bad { what: "a version of SDF from 1.4 to 1.12", .. }), "{version}: {why:?}");
    }
    let without = sdf("<sdf><model name='m'><link name='a'/></model></sdf>").expect_err("no version").why;
    assert!(matches!(without, Why::Missing { what: "version" }));
}

#[test]
fn a_file_made_to_choke_the_reader_is_done_at_once() {
    // every joint asks for the end of a long way of frames
    let frames = many(6_000, |at| format!("<frame name='f{}' attached_to='f{at}'/>", at + 1));
    let joints = many(2_000, |at| {
        format!("<link name='l{at}'/><joint name='j{at}' type='fixed'><parent>f6000</parent><child>l{at}</child></joint>")
    });
    let robot = model(&format!("<link name='a'/><frame name='f0' attached_to='a'/>{frames}{joints}"));
    assert_eq!(robot.joints().len(), 2_000);

    let frames = many(20_000, |at| format!("<frame name='f{at}'/>"));
    assert!(matches!(refused(&frames), Why::TooMany { what: "links, joints and frames", .. }));
    let deep = format!("{}{}", "<model name='m'>".repeat(40), "</model>".repeat(40));
    assert!(matches!(refused(&deep), Why::TooMany { what: "models in models", most: 32 }));
    let wide = many(2_000, |at| format!("<model name='m{at}'/>"));
    assert!(matches!(refused(&wide), Why::TooMany { what: "models", .. }));
    let long = format!("<link name='{}'/>", "n".repeat(2_000));
    assert!(matches!(refused(&long), Why::Bad { what: "name", .. }));
    let entity = "<!DOCTYPE sdf [<!ENTITY a 'a'>]><sdf version='1.9'><model name='&a;'/></sdf>";
    assert!(matches!(sdf(entity).expect_err("a document type").why, Why::Xml(_)));
}

#[test]
fn the_axis_without_an_element_is_z() {
    let robot = model(&format!("<link name='a'/><link name='b'/>{}", joined("prismatic", "")));
    assert!(matches!(joint(&robot, "j").kind, Kind::Sliding { axis, range: None, .. } if axis == Axis::Z));
    assert_place(posed(&robot, "b", &[("j", length(0.5))]), [0.0, 0.0, 0.5], X, Z);
}
