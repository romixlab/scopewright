//! MJCF files made up here. The poses are those of `MuJoCo` 4.2.0 and, to the same twelve digits, those of a Python
//! program with 4 by 4 matrices.

use crate::urdf::path;
use crate::{angle, assert_place, length, position};
use sw_robot::{
    Axis, FolderError, Form, JointState, JointValue, Kind, MemoryFolder, PathFlaw, Place, Placed, Reading, Robot, RobotError, Role, Shape,
    TreeError, Turn, What, Why, read,
};

const PICKER: &str = include_str!("picker/picker.xml");
const ARM: &str = include_str!("picker/parts/arm.xml");

/// Reads the first of these files from a folder that has them and one mesh.
fn files(files: &[(&str, &str)]) -> Result<Reading, RobotError> {
    let mut folder = MemoryFolder::new(Some("picker".to_owned()));
    folder.put(path("shapes/shell.stl"), Vec::new());
    for (name, text) in files {
        folder.put(path(name), text.as_bytes().to_vec());
    }
    read(&folder, &path(files[0].0))
}

fn picker() -> Reading {
    files(&[("picker.xml", PICKER), ("parts/arm.xml", ARM)]).expect("the picker")
}

fn mjcf(text: &str) -> Result<Reading, RobotError> {
    files(&[("r.xml", text)])
}

/// A file with this in its world.
fn world(inside: &str) -> Result<Reading, RobotError> {
    mjcf(&format!("<mujoco><worldbody>{inside}</worldbody></mujoco>"))
}

fn shapes(robot: &Robot, part: &str) -> Vec<Shape> {
    robot.parts()[usize::from(robot.part(part).expect(part).get())].shapes.clone()
}

/// The turn of a body with these attributes, after this element.
fn turn(before: &str, attributes: &str) -> [f64; 4] {
    let text = format!("<mujoco>{before}<worldbody><body {attributes}/></worldbody></mujoco>");
    mjcf(&text).expect(attributes).robot.joints()[0].origin.turn.wxyz()
}

fn refused(inside: &str) -> Why {
    mjcf(&format!("<mujoco>{inside}</mujoco>")).expect_err(inside).why
}

fn told(reading: &Reading) -> Vec<String> {
    reading.notes.list.iter().map(|note| note.what.to_string()).collect()
}

/// The place of each part of the picker, with these values of its joints.
fn posed(robot: &Robot) -> impl Fn(&str) -> Place {
    let joint = |name| robot.joint(name).expect(name);
    let cart = Place {
        at: position([1.5, 2.5, 0.4]),
        turn: Turn::from_wxyz([0.5, 0.5, -0.5, 0.5]).expect("a turn"),
    };
    let eighth = Turn::about(Axis::X, crate::radians(std::f64::consts::FRAC_PI_4));
    let values = [
        (joint("roll"), JointValue::Place(cart)),
        (joint("turn"), angle(0.5)),
        (joint("lift"), angle(-0.4)),
        (joint("knob"), JointValue::Turn(eighth)),
        (joint("left"), length(0.03)),
    ];
    let pose = robot.pose(&values).expect("a pose");
    // it follows: 0.01 at rest, 0.001 more, and half of what the left one moves
    let Some(JointState::Within(JointValue::Length(right))) = pose.joint(joint("right")) else {
        panic!("no value of the follower")
    };
    assert!((right.get() - 0.026).abs() < 1e-12, "{right:?}");
    move |part| match pose.part(robot.part(part).expect(part)) {
        Some(Placed::Known(place)) => place,
        other => panic!("{part} is not known: {other:?}"),
    }
}

#[test]
fn every_body_of_the_picker_is_where_other_programs_say() {
    let robot = picker().robot;
    let place = posed(&robot);
    let hand_x = [0.82429428143, 0.481507866962, 0.297807171936];
    let hand_z = [0.532713819065, -0.481507866962, -0.695964195222];
    let arm_z = [-0.206178522199, -0.680954955847, -0.702702472666];
    for (part, at, x_axis, z_axis) in [
        ("world", [0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ("cart", [1.5, 2.5, 0.4], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
        (
            "shoulder",
            [1.484943998354, 2.441969759063, 0.42441078121],
            arm_z,
            [0.191715738998, -0.732325302108, 0.653410075919],
        ),
        (
            "wrist",
            [1.525759903636, 2.147808970881, 0.563520506412],
            [0.959549629985, 0.0, -0.281539531143],
            arm_z,
        ),
        ("palm", [1.50926562186, 2.093332574413, 0.507304308599], hand_x, hand_z),
        ("finger_left", [1.577116026884, 2.093332574413, 0.487396457434], hand_x, hand_z),
        (
            "finger_right",
            [1.506226718681, 2.051922897854, 0.461785040648],
            hand_x.map(|number| -number),
            hand_z,
        ),
    ] {
        assert_place(place(part), at, x_axis, z_axis);
    }
}

#[test]
fn planes_boxes_and_meshes_of_the_picker_are_read() {
    let robot = picker().robot;
    let floor = &shapes(&robot, "world")[0];
    assert!(matches!(floor.form, Form::Plane { sides: [None, Some(long)] } if (long.get() - 4.0).abs() < 1e-12));
    let cart = shapes(&robot, "cart");
    assert!(matches!(cart[0].form, Form::Box { sides } if sides.map(|side| side.get()) == [0.6, 0.4, 0.1]));
    assert_eq!((cart[0].role, cart[1].role), (Role::Seen, Role::Both));
    assert_eq!(cart.len(), 2, "the lost mesh is left out");
    // by the file the mesh moves by refpos and turns by refquat, both back, before the shape places it
    assert_eq!(cart[1].form, Form::Mesh { path: path("shapes/shell.stl"), scale: [0.001; 3] });
    assert_place(cart[1].place, [0.02, -0.03, 0.11], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]);
}

#[test]
fn the_shapes_of_the_arm_have_the_sizes_of_their_classes() {
    let robot = picker().robot;
    let place = posed(&robot);
    let upper = &shapes(&robot, "shoulder")[0];
    let Form::Capsule { radius, length } = upper.form else {
        panic!("{upper:?}")
    };
    assert_eq!(radius.get(), 0.02);
    assert!((length.get() - 2.0 * 0.158113883008).abs() < 1e-11, "{length:?}");
    assert_place(
        place("shoulder").then(upper.place),
        [1.503392433093, 2.298073215955, 0.487287168964],
        [0.256223960281, 0.414428999053, 0.873268507918],
        [-0.116678146085, 0.910081647295, -0.397665192696],
    );
    // the radius is its own and the length that of the default
    let pad = &shapes(&robot, "palm")[0].form;
    assert!(matches!(pad, Form::Capsule { radius, length } if (radius.get(), length.get()) == (0.03, 0.2)));
    let tip = &shapes(&robot, "finger_left")[0];
    assert!(matches!(tip.form, Form::Box { sides } if sides.map(|side| side.get()) == [0.01, 0.02, 0.06]));
    assert_eq!(tip.role, Role::Touched, "a shape of group 3");
    let other = &shapes(&robot, "finger_right")[0].form;
    assert!(matches!(other, Form::Ellipsoid { radii } if radii.map(|radius| radius.get()) == [0.005, 0.01, 0.03]));
}

#[test]
fn what_is_not_read_is_listed_with_its_file_and_line() {
    let notes = picker().notes;
    let told: Vec<_> = notes.list.iter().map(|note| (note.what.to_string(), note.file.as_str(), note.line)).collect();
    let unread = |name: &str, line| (format!("<{name}> is not read"), "picker.xml", line);
    let lost = "the mesh shapes/lost.obj is not in the folder; its shape is left out".to_owned();
    let open = "parts hold each other in a closed loop, which is shown open".to_owned();
    let wanted = [
        unread("option", 4),
        (lost, "picker.xml", 17),
        unread("material", 18),
        unread("light", 21),
        (open, "picker.xml", 33),
        unread("actuator", 35),
    ];
    assert_eq!(told, wanted);
}

#[test]
fn limits_are_in_degrees_unless_the_file_says_radians() {
    let robot = picker().robot;
    let kind = |name| robot.joints()[usize::from(robot.joint(name).expect(name).get())].kind;
    let Kind::Turning { axis, range, .. } = kind("lift") else {
        panic!("{:?}", kind("lift"))
    };
    assert_eq!((axis, range.to.get()), (Axis::Y, std::f64::consts::FRAC_PI_2));
    let Kind::Ball { most: Some(most) } = kind("knob") else {
        panic!("{:?}", kind("knob"))
    };
    assert!((most.get() - std::f64::consts::FRAC_PI_3).abs() < 1e-12, "{most:?}");
    let radians = mjcf("<mujoco><compiler angle='radian'/><worldbody><body><joint range='-1 2'/></body></worldbody></mujoco>");
    let kind = radians.expect("a robot").robot.joints()[0].kind;
    assert!(matches!(kind, Kind::Turning { axis: Axis::Z, range, .. } if (range.from.get(), range.to.get()) == (-1.0, 2.0)));
}

#[test]
fn a_joint_is_limited_when_the_file_says_so() {
    let kind = |before: &str, joint: &str| {
        let text = format!("<mujoco>{before}<worldbody><body><joint {joint}/></body></worldbody></mujoco>");
        let reading = mjcf(&text).expect(joint);
        (matches!(reading.robot.joints()[0].kind, Kind::Turning { .. }), reading.notes.list.len())
    };
    let by_word = "<compiler autolimits='false'/>";
    assert_eq!(kind("", "range='-1 1'"), (true, 0));
    assert_eq!(kind("", "range='-1 1' limited='false'"), (false, 0));
    assert_eq!(kind(by_word, "range='-1 1'"), (false, 0));
    assert_eq!(kind(by_word, "range='-1 1' limited='true'"), (true, 0));
    // a range that is none is told
    assert_eq!(kind("", "range='1 -1'"), (false, 1));
    assert_eq!(kind("", "limited='true'"), (false, 1));
}

#[test]
fn a_turn_is_said_in_five_ways() {
    let near = |turn: [f64; 4], wanted: [f64; 4]| {
        // a turn and its negative are one
        let sign = if turn.iter().zip(wanted).map(|(a, b)| a * b).sum::<f64>() < 0.0 {
            -1.0
        } else {
            1.0
        };
        assert!(turn.iter().zip(wanted).all(|(a, b)| (a * sign - b).abs() < 1e-6), "{turn:?} is not {wanted:?}");
    };
    let half = std::f64::consts::FRAC_1_SQRT_2;
    near(turn("", "quat='2 0 0 2'"), [half, 0.0, 0.0, half]);
    near(turn("", "axisangle='0 0 3 90'"), [half, 0.0, 0.0, half]);
    near(turn("", "xyaxes='1 1 0 0 1 1'"), [0.820473, 0.424708, 0.17592, 0.339851]);
    near(turn("", "xyaxes='0 1 0 1 0 0'"), [0.0, half, half, 0.0]);
    near(turn("", "zaxis='0 0 -1'"), [0.0, 1.0, 0.0, 0.0]);
    // a large letter is an axis that stays, a small one an axis that turns with the body
    near(turn("<compiler eulerseq='XYz'/>", "euler='10 20 30'"), [0.951549, 0.127679, 0.144878, 0.239298]);
    near(turn("<compiler angle='radian'/>", "euler='0 0 1.5707963267948966'"), [half, 0.0, 0.0, half]);
    // of two compilers the later counts
    near(
        turn("<compiler angle='radian'/><compiler angle='degree'/>", "euler='0 0 90'"),
        [half, 0.0, 0.0, half],
    );
    assert!(matches!(refused("<worldbody><body quat='1 0 0 0' euler='1 2 3'/></worldbody>"), Why::Bad { .. }));
    assert!(matches!(refused("<worldbody><body quat='0 0 0 0'/></worldbody>"), Why::Bad { what: "quat", .. }));
}

#[test]
fn an_equality_is_followed_only_as_a_straight_line() {
    let joints = |equality: &str| {
        let bodies = "<body><joint name='a'/></body><body><joint name='b'/></body>";
        let text = format!("<mujoco><worldbody>{bodies}</worldbody><equality>{equality}</equality></mujoco>");
        mjcf(&text).map(|reading| (reading.robot.joints()[0].follows.map(|follow| follow.factor), told(&reading).len()))
    };
    assert_eq!(joints("<joint joint1='a' joint2='b'/>").expect("a robot"), (Some(1.0), 0));
    assert_eq!(joints("<joint joint1='a' joint2='b' polycoef='0 -2 0 0 0'/>").expect("a robot"), (Some(-2.0), 0));
    assert_eq!(joints("<joint joint1='a' joint2='b' polycoef='0 1 3 0 0'/>").expect("a robot"), (None, 1));
    assert_eq!(joints("<joint joint1='a' joint2='b' active='false'/>").expect("a robot"), (None, 1));
    assert_eq!(joints("<joint joint1='a'/>").expect("a robot"), (None, 1));
    // the second would close a ring
    let ring = "<joint joint1='a' joint2='b'/><joint joint1='b' joint2='a'/>";
    assert_eq!(joints(ring).expect("a robot"), (Some(1.0), 1));
    assert!(matches!(
        joints("<joint joint1='a' joint2='c'/>").expect_err("no such joint").why,
        Why::Bad { what: "joint2", .. }
    ));
}

#[test]
fn an_included_file_stays_in_the_folder_and_comes_once() {
    let main = |file: &str| format!("<mujoco>\n<include file='{file}'/></mujoco>");
    for (file, flaw) in [
        ("../a.xml", PathFlaw::Up),
        ("/etc/passwd", PathFlaw::Absolute),
        ("C:\\a.xml", PathFlaw::Absolute),
    ] {
        let error = mjcf(&main(file)).expect_err(file);
        assert!(matches!(&error.why, Why::Path(path) if path.flaw == flaw), "{error}");
        assert_eq!(error.line, Some(2));
        assert!(error.to_string().contains(&file.escape_debug().to_string()), "{error} does not name {file}");
    }
    let lost = mjcf(&main("a.xml")).expect_err("no such file");
    assert!(matches!(lost.why, Why::Named { why: FolderError::Missing, .. }), "{lost}");
    // itself, and two that include each other
    assert!(matches!(mjcf(&main("r.xml")).expect_err("a ring").why, Why::Bad { .. }));
    let ring = files(&[("r.xml", &main("a.xml")), ("a.xml", "<x><include file='r.xml'/></x>")]);
    assert!(matches!(ring.expect_err("a ring").why, Why::Bad { .. }));
    // an error in an included file has the name and line of that file
    let bad = files(&[
        ("r.xml", &main("a.xml")),
        ("a.xml", "<x>\n\n<worldbody><body pos='1 2'/></worldbody></x>"),
    ]);
    let bad = bad.expect_err("two numbers");
    assert_eq!((bad.file, bad.line), (path("a.xml"), Some(3)));
}

#[test]
fn the_number_and_size_of_files_have_limits() {
    let many: String = (0..70).map(|number| format!("<include file='{number}.xml'/>")).collect::<Vec<_>>().concat();
    let names: Vec<_> = (0..70).map(|number| format!("{number}.xml")).collect();
    let main = format!("<mujoco>{many}</mujoco>");
    let mut all = vec![("r.xml", main.as_str())];
    all.extend(names.iter().map(|name| (name.as_str(), "<x/>")));
    assert!(matches!(files(&all).expect_err("71 files").why, Why::TooMany { what: "files", .. }));
    // each fits alone
    let large = format!("<x>{}</x>", " ".repeat(9 << 20));
    let two = "<mujoco><include file='a.xml'/><include file='b.xml'/></mujoco>";
    let error = files(&[("r.xml", two), ("a.xml", &large), ("b.xml", &large)]).expect_err("18 MiB");
    assert!(matches!(error.why, Why::Bad { .. }), "{error}");
}

#[test]
fn a_mesh_stays_in_the_folder() {
    let asset = |compiler: &str, file: &str| {
        let text = format!(
            "<mujoco><compiler {compiler}/><asset><mesh name='m' file='{file}'/></asset>
             <worldbody><geom type='mesh' mesh='m'/></worldbody></mujoco>"
        );
        mjcf(&text).map(|reading| shapes(&reading.robot, "world"))
    };
    for (compiler, file) in [
        ("", "../a.stl"),
        ("meshdir='shapes'", "/shell.stl"),
        ("meshdir='shapes'", "../shapes/shell.stl"),
        ("meshdir='/shapes'", "shell.stl"),
        ("meshdir='..'", "shell.stl"),
    ] {
        let error = asset(compiler, file).expect_err(file);
        assert!(matches!(error.why, Why::Path(_)), "{compiler} {file}: {error}");
    }
    for (compiler, file) in [
        ("", "shapes/shell.stl"),
        ("assetdir='shapes'", "shell.stl"),
        ("assetdir='no' meshdir='shapes/'", "shell.stl"),
        ("meshdir='shapes' strippath='true'", "far/away/shell.stl"),
    ] {
        let shapes = asset(compiler, file).expect(file);
        assert!(
            matches!(&shapes[0].form, Form::Mesh { path, .. } if path.as_str() == "shapes/shell.stl"),
            "{compiler} {file}"
        );
    }
}

#[test]
fn files_that_are_no_robot_are_refused() {
    let nested = |tag: &str, most: usize| format!("{}{}", format!("<{tag}>").repeat(most), format!("</{tag}>").repeat(most));
    let deep = format!("<worldbody>{}</worldbody>", nested("body", 300));
    assert!(matches!(refused(&deep), Why::Tree(TreeError::TooMany { .. })));
    let wide = format!("<worldbody>{}</worldbody>", "<body/>".repeat(5_000));
    assert!(matches!(refused(&wide), Why::TooMany { what: "parts", .. }));
    let twice = "<worldbody><body name='a'/><body name='a'/></worldbody>";
    assert!(matches!(refused(twice), Why::Tree(TreeError::Twice { .. })));
    for bad in [
        "<worldbody><geom class='no' size='1'/></worldbody>",
        "<worldbody><geom type='cube' size='1'/></worldbody>",
        "<worldbody><geom type='mesh' mesh='no'/></worldbody>",
        "<worldbody><geom size='-1'/></worldbody>",
        "<worldbody><geom size='1 2 3 4'/></worldbody>",
        "<worldbody><geom size='nan'/></worldbody>",
        "<worldbody><geom fromto='0 0 0 0 0 0' type='capsule' size='1'/></worldbody>",
        "<worldbody><body><joint type='hinged'/></body></worldbody>",
        "<worldbody><body><joint axis='0 0 0'/></body></worldbody>",
        "<worldbody><body pos='1e300 0 0'/></worldbody>",
        "<compiler angle='turns'/>",
        "<compiler eulerseq='xyzx'/>",
        "<compiler coordinate='global'/>",
        "<default><default class='a'/><default class='a'/></default>",
    ] {
        assert!(matches!(refused(bad), Why::Bad { .. }), "{bad}: {}", refused(bad));
    }
    assert!(matches!(refused("<default><default/></default>"), Why::Missing { what: "class" }));
}

#[test]
fn what_would_take_long_together_has_a_limit() {
    let refused = |inside: &str| match refused(inside) {
        Why::TooMany { what, .. } => what,
        other => panic!("{other}"),
    };
    let body = |inside: &str| format!("<worldbody><body>{inside}</body></worldbody>");
    assert_eq!(refused(&body(&"<joint/>".repeat(7))), "joints in one body");
    assert_eq!(refused(&body(&"<geom size='1'/>".repeat(20_000))), "shapes");
    assert_eq!(refused(&format!("<default>{}</default>", "<geom/>".repeat(40))), "elements in a class");
    let nested: Vec<_> = (0..40).map(|number| format!("<default class='{number}'>")).collect();
    assert_eq!(refused(&format!("{}{}", nested.concat(), "</default>".repeat(40))), "classes in classes");
}

#[test]
fn a_long_text_that_many_shapes_share_is_not_read_for_ever() {
    let geoms = "<geom/>".repeat(5_000);
    let blanks = " ".repeat(1 << 20);
    let in_a_class = format!("<default><geom size='{blanks}1'/></default><worldbody>{geoms}</worldbody>");
    let name = "a".repeat(1 << 20);
    let as_a_name = format!(
        "<default><default class='{name}'><geom size='1'/></default></default><worldbody><body childclass='{name}'>{geoms}</body></worldbody>"
    );
    for text in [in_a_class, as_a_name] {
        let why = refused(&text);
        assert!(matches!(why, Why::TooMany { what: "bytes in the classes of its elements", .. }), "{why}");
    }
}

#[test]
fn what_makes_more_bodies_is_refused_with_its_name() {
    for tag in ["replicate", "composite", "flexcomp", "attach"] {
        let error = world(&format!("<body>\n<{tag}/></body>")).expect_err(tag);
        assert!(matches!(error.why, Why::Needs { .. }), "{error}");
        assert!(error.to_string().contains(&format!("<{tag}>")), "{error}");
        assert_eq!(error.line, Some(2));
    }
}

#[test]
fn a_setting_that_is_not_used_is_told() {
    let reading = mjcf("<mujoco><compiler fusestatic='true' discardvisual='false'/></mujoco>").expect("a robot");
    assert_eq!(told(&reading), ["fusestatic is not used"]);
}

#[test]
fn an_empty_world_is_one_part() {
    let reading = world("").expect("a robot");
    assert_eq!((reading.robot.parts().len(), reading.robot.joints().len()), (1, 0));
    assert_eq!(reading.notes.list.len(), 0);
}

#[test]
fn a_mesh_that_is_turned_and_scaled_unevenly_is_told() {
    let text = "<mujoco><asset><mesh name='m' file='shapes/shell.stl' scale='1 2 1' refquat='1 1 0 0'/></asset>
                <worldbody><geom type='mesh' mesh='m'/></worldbody></mujoco>";
    let reading = mjcf(text).expect("a robot");
    assert_eq!(shapes(&reading.robot, "world"), []);
    assert_eq!(reading.notes.list[0].what, What::Skewed { path: "shapes/shell.stl".to_owned() });
}

#[test]
fn a_mesh_without_a_name_has_that_of_its_file() {
    let found = |geom: &str| {
        let asset = "<asset><mesh file='shapes/shell.v2.stl'/></asset>";
        let text = format!("<mujoco>{asset}<worldbody><geom type='mesh' mesh='{geom}'/></worldbody></mujoco>");
        mjcf(&text).map(|reading| told(&reading))
    };
    assert_eq!(
        found("shell.v2").expect("a robot"),
        ["the mesh shapes/shell.v2.stl is not in the folder; its shape is left out"]
    );
    assert!(matches!(found("shell").expect_err("another name").why, Why::Bad { what: "mesh", .. }));
    let twice = "<asset><mesh file='shapes/shell.stl'/><mesh name='shell' file='shapes/shell.stl'/></asset>";
    assert!(matches!(refused(twice), Why::Bad { .. }));
}
