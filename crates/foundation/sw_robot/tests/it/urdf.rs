//! URDF files made up here. The poses are those of a Python program with 4 by 4 matrices, and `MuJoCo` 4.2.0 gives the
//! same twelve digits for the crane.

use crate::{angle, assert_place, length, position};
use sw_robot::{
    Axis, FilePath, FolderError, Form, JointState, Kind, MemoryFolder, PathFlaw, Placed, Reading, RobotError, Role, TreeError, What, Why,
    read,
};

const CRANE: &str = include_str!("crane.urdf");

pub fn path(text: &str) -> FilePath {
    FilePath::new(text).expect("a path")
}

/// Reads the file `robot.urdf` from a folder `crane` that has one mesh.
fn urdf(text: &str) -> Result<Reading, RobotError> {
    let mut folder = MemoryFolder::new(Some("crane".to_owned()));
    folder.put(path("robot.urdf"), text.as_bytes().to_vec());
    folder.put(path("meshes/mast.stl"), Vec::new());
    read(&folder, &path("robot.urdf"))
}

/// Why a robot with this in it, beside the links `a` and `b`, is refused, and its line.
fn refused(inside: &str) -> (Option<u32>, Why) {
    let error = urdf(&format!("<robot name='r'>\n<link name='a'/><link name='b'/>\n{inside}\n</robot>")).expect_err(inside);
    assert_eq!(error.file, path("robot.urdf"));
    (error.line, error.why)
}

/// What `one` makes of each number below `most`, one after the other.
fn many(most: usize, one: impl Fn(usize) -> String) -> String {
    (0..most).map(one).collect()
}

/// A joint from `a` to `b` with this in it.
fn joined(kind: &str, inside: &str) -> String {
    format!("<joint name='j' type='{kind}'><parent link='a'/><child link='b'/>{inside}</joint>")
}

/// How the joint `j` with this in it moves.
fn kind(kind: &str, inside: &str) -> (Kind, Vec<What>) {
    let joint = joined(kind, inside);
    let reading = urdf(&format!("<robot name='r'><link name='a'/><link name='b'/>{joint}</robot>")).expect(inside);
    let notes = reading.notes.list.into_iter().map(|note| note.what).collect();
    (reading.robot.joints()[0].kind, notes)
}

#[test]
fn every_part_of_the_crane_is_where_other_programs_say() {
    let crane = urdf(CRANE).expect("the crane").robot;
    let joint = |name| crane.joint(name).expect(name);
    let values = [
        (joint("slew"), angle(0.9)),
        (joint("luff"), angle(0.4)),
        (joint("travel"), length(0.7)),
        (joint("hoist"), length(0.35)),
    ];
    let pose = crane.pose(&values).expect("a pose");
    let boom_x = [0.377449604532, 0.791900323608, 0.480026742492];
    let boom_z = [-0.254899066359, -0.409497827052, 0.875978307727];
    for (part, at, x_axis, z_axis) in [
        ("foot", [0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        (
            "mast",
            [0.0, 0.0, 0.05],
            [0.446916479814, 0.888854464203, 0.101011888094],
            [-0.087791788129, -0.068791964334, 0.993760669166],
        ),
        ("boom", [-0.060658497773, 0.00633508922, 1.252613991808], boom_x, boom_z),
        ("trolley", [0.329536060077, 0.818710304181, 1.688841818914], boom_x, boom_z),
        ("hook", [0.418750733303, 0.962034543649, 1.382249411209], boom_x, boom_z),
        // it has no value of its own: it winds 12.5 rad per metre of the hoist
        (
            "drum",
            [-0.098162474776, -0.184650089274, 0.129173689298],
            [0.387428554969, -0.133185536378, -0.91222844052],
            [0.797942670598, -0.447137311495, 0.404172882697],
        ),
    ] {
        let Some(Placed::Known(place)) = pose.part(crane.part(part).expect(part)) else {
            panic!("{part} is not known");
        };
        assert_place(place, at, x_axis, z_axis);
    }
    assert_eq!(pose.joint(joint("winding")), Some(JointState::Within(angle(4.675))));
}

#[test]
fn the_shapes_of_the_crane_are_read() {
    let crane = urdf(CRANE).expect("the crane").robot;
    let shapes = |part| crane.parts()[usize::from(crane.part(part).expect(part).get())].shapes.clone();
    let foot = shapes("foot");
    assert!(matches!(&foot[0].form, Form::Box { sides } if sides.map(|side| side.get()) == [0.6, 0.4, 0.1]));
    assert!(matches!(&foot[1].form, Form::Cylinder { radius, length } if (radius.get(), length.get()) == (0.35, 0.1)));
    assert_eq!((foot[0].role, foot[1].role), (Role::Seen, Role::Touched));
    let hook = shapes("hook");
    assert!(matches!(&hook[0].form, Form::Capsule { radius, length } if (radius.get(), length.get()) == (0.01, 0.06)));
    // a quarter turn about Y lays Z along X
    assert_place(hook[0].place, [0.0, 0.0, -0.05], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]);
    let mast = shapes("mast");
    assert_eq!(mast.len(), 1, "the lost mesh is left out");
    assert_eq!(mast[0].form, Form::Mesh { path: path("meshes/mast.stl"), scale: [0.001, 0.001, -0.001] });
    assert_eq!(mast[0].place.at, position([0.0, 0.0, 0.5]));
}

#[test]
fn what_is_not_read_is_listed_once_with_its_line() {
    let notes = urdf(CRANE).expect("the crane").notes;
    let told: Vec<_> = notes.list.iter().map(|note| (note.what.to_string(), note.line, note.times.get())).collect();
    let unread = |name: &str| format!("<{name}> is not read");
    let lost = "the mesh meshes/lost.dae is not in the folder; its shape is left out".to_owned();
    // the material at the top and in two shapes
    let wanted = [
        (unread("material"), 4, 3),
        (unread("inertial"), 15, 1),
        (lost, 23, 1),
        (unread("dynamics"), 62, 1),
        (unread("gazebo"), 64, 1),
    ];
    assert_eq!(told, wanted);
    assert_eq!(notes.left_out.get(), 0);
}

#[test]
fn the_kinds_of_joints_and_their_limits() {
    let (slew, _) = kind("revolute", "<axis xyz='0 0 5'/><limit lower='-1' upper='2' effort='3' velocity='4'/>");
    let Kind::Turning { axis, range, most } = slew else {
        panic!("{slew:?}")
    };
    assert_eq!((axis, range.from.get(), range.to.get()), (Axis::Z, -1.0, 2.0));
    assert_eq!((most.torque.map(|most| most.get()), most.speed.map(|most| most.get())), (Some(3.0), Some(4.0)));
    // a bound left out is 0, and an axis left out is X
    let (slide, _) = kind("prismatic", "<limit upper='0.5' effort='3' velocity='4'/>");
    let Kind::Sliding { axis, range: Some(range), most } = slide else {
        panic!("{slide:?}")
    };
    assert_eq!((axis, range.from.get(), range.to.get()), (Axis::X, 0.0, 0.5));
    assert_eq!(most.force.map(|most| most.get()), Some(3.0));
    assert_eq!(kind("fixed", ""), (Kind::Fixed, vec![]));
    assert_eq!(kind("floating", ""), (Kind::Free, vec![]));
    assert!(matches!(kind("continuous", ""), (Kind::Continuous { .. }, notes) if notes.is_empty()));
}

#[test]
fn limits_that_say_nothing_are_told() {
    let none = || vec![What::NoLimits { joint: "j".to_owned() }];
    for inside in ["", "<limit effort='1' velocity='1'/>", "<limit lower='1' upper='-1'/>"] {
        assert!(matches!(kind("revolute", inside), (Kind::Continuous { .. }, notes) if notes == none()), "{inside}");
        assert!(
            matches!(kind("prismatic", inside), (Kind::Sliding { range: None, .. }, notes) if notes == none()),
            "{inside}"
        );
    }
    assert_eq!(kind("planar", ""), (Kind::Free, vec![What::Planar { joint: "j".to_owned() }]));
}

#[test]
fn a_mesh_outside_the_folder_is_refused_with_its_name() {
    let mesh = |name: &str| refused(&format!("<link name='c'><visual><geometry><mesh filename='{name}'/></geometry></visual></link>"));
    for (name, flaw) in [
        ("../secret.stl", PathFlaw::Up),
        ("package://crane/../../secret.stl", PathFlaw::Up),
        ("package://../secret.stl", PathFlaw::Up),
        ("/home/me/secret.stl", PathFlaw::Absolute),
        ("file:///home/me/secret.stl", PathFlaw::Absolute),
        ("https://example.com/secret.stl", PathFlaw::Absolute),
        ("C:\\secret.stl", PathFlaw::Absolute),
    ] {
        let (line, why) = mesh(name);
        assert_eq!(line, Some(3), "{name}");
        assert!(matches!(&why, Why::Path(error) if error.flaw == flaw), "{name}: {why:?}");
        assert!(why.to_string().contains("secret.stl"), "{why}");
    }
}

#[test]
fn a_package_is_the_folder_or_a_folder_in_it() {
    let found = |folder: &str, files: &[&str]| {
        let mut there = MemoryFolder::new(Some(folder.to_owned()));
        let text =
            "<robot name='r'><link name='a'><visual><geometry><mesh filename='package://arm/m/a.stl'/></geometry></visual></link></robot>";
        there.put(path("urdf/arm.urdf"), text.as_bytes().to_vec());
        for file in files {
            there.put(path(file), Vec::new());
        }
        let reading = read(&there, &path("urdf/arm.urdf")).expect("a robot");
        reading.robot.parts()[0].shapes.first().map(|shape| match &shape.form {
            Form::Mesh { path, .. } => path.to_string(),
            other => panic!("{other:?}"),
        })
    };
    assert_eq!(found("ws", &["arm/m/a.stl"]).as_deref(), Some("arm/m/a.stl"));
    assert_eq!(found("arm-main", &["m/a.stl"]).as_deref(), Some("m/a.stl"));
    assert_eq!(found("arm", &["m/a.stl", "arm/m/a.stl"]).as_deref(), Some("m/a.stl"));
    assert_eq!(found("ws", &["m/a.stl", "arm/m/a.stl"]).as_deref(), Some("arm/m/a.stl"));
    assert_eq!(found("ws", &["other/m/a.stl"]), None);
}

#[test]
fn a_file_for_xacro_is_refused_with_the_advice() {
    for text in [
        "<robot name='r' xmlns:xacro='http://www.ros.org/wiki/xacro'>\n<xacro:property name='x' value='1'/></robot>",
        "<robot name='r'>\n<xacro:include filename='a.xacro'/></robot>",
        "<robot name='r'>\n<link name='${prefix}a'/></robot>",
        "<robot name='r'>\n<link name='a'><visual><geometry><mesh filename='$(find arm)/a.stl'/></geometry></visual></link></robot>",
    ] {
        let error = urdf(text).expect_err(text);
        assert!(matches!(error.why, Why::Xacro), "{error:?}");
        assert!(error.to_string().starts_with("robot.urdf, line 2: "), "{error}");
        assert!(error.to_string().contains("expand it with xacro first"), "{error}");
    }
}

#[test]
fn what_no_robot_has_is_refused_with_its_line() {
    let is_bad = |inside: &str, wrong: &str| {
        let (line, why) = refused(inside);
        assert_eq!(line, Some(3), "{inside}");
        assert!(matches!(&why, Why::Bad { value, .. } if value == wrong), "{inside}: {why:?}");
    };
    for number in ["nan", "inf", "-infinity", "1e10", "1,0", "0x1", ""] {
        is_bad(&joined("fixed", &format!("<origin xyz='0 0 {number}'/>")), &format!("0 0 {number}"));
    }
    is_bad(&joined("fixed", "<origin rpy='0 0 0 0'/>"), "0 0 0 0");
    is_bad(&joined("continuous", "<axis xyz='0 0 0'/>"), "0 0 0");
    is_bad(&joined("screw", ""), "screw");
    is_bad("<joint name='j' type='fixed'><parent link='a'/><child link='z'/></joint>", "z");
    is_bad(&joined("continuous", "<mimic joint='z'/>"), "z");
    let shape = |shape: &str| format!("<link name='c'><visual><geometry>{shape}</geometry></visual></link>");
    is_bad(&shape("<box size='1 -1 1'/>"), "1 -1 1");
    is_bad(&shape("<mesh filename='meshes/mast.stl' scale='1 0 1'/>"), "1 0 1");
    assert!(matches!(refused(&shape("<sphere/>")), (Some(3), Why::Missing { what: "radius" })));
    assert!(matches!(refused(&shape("")), (Some(3), Why::Missing { .. })));
    assert!(matches!(refused("<link/>"), (Some(3), Why::Missing { what: "name" })));
}

#[test]
fn links_that_are_no_tree_are_refused() {
    let tree = |inside: &str| match refused(inside).1 {
        Why::Tree(why) => why,
        other => panic!("{other:?}"),
    };
    let both = |first: &str, second: &str| {
        format!(
            "<joint name='1' type='fixed'><parent link='a'/><child link='b'/></joint>\
             <joint name='2' type='fixed'><parent link='{first}'/><child link='{second}'/></joint>"
        )
    };
    assert_eq!(tree(""), TreeError::TwoRoots { first: "a".to_owned(), other: "b".to_owned() });
    assert_eq!(tree(&both("b", "a")), TreeError::Loop { part: "a".to_owned() });
    assert_eq!(tree(&both("a", "b")), TreeError::TwoJoints { part: "b".to_owned() });
    assert_eq!(tree("<link name='a'/>"), TreeError::Twice { name: "a".to_owned() });
    assert_eq!(tree(&joined("continuous", "<mimic joint='j'/>")), TreeError::BadFollow { joint: "j".to_owned() });
    assert!(matches!(urdf("<robot name='r'/>").map_err(|error| error.why), Err(Why::Tree(TreeError::Empty))));
}

#[test]
fn an_error_repeats_only_the_start_of_a_long_name() {
    let name = "n".repeat(100_000);
    let hangs_on = |parent| format!("<joint name='{parent}' type='fixed'><parent link='{parent}'/><child link='{name}'/></joint>");
    for inside in [
        format!("<link name='{name}'/><link name='{name}'/>"),
        format!("<link name='{name}'/>{}{}", hangs_on("a"), hangs_on("b")),
    ] {
        let error = refused(&inside).1.to_string();
        assert!(error.contains("nnn"), "{error}");
        assert!(error.len() < 300, "an error of {} bytes", error.len());
    }
}

#[test]
fn a_file_that_is_no_robot_is_refused() {
    let why = |text: &str| urdf(text).expect_err(text).why;
    assert!(matches!(why("<svg/>"), Why::NotARobot));
    assert!(matches!(why("solid ascii"), Why::Xml(_)));
    assert!(matches!(why("<robot name='r'>"), Why::Xml(_)));
    let mut folder = MemoryFolder::default();
    let missing = read(&folder, &path("robot.urdf")).expect_err("no file");
    assert!(matches!(missing.why, Why::Folder(FolderError::Missing)));
    folder.put(path("robot.urdf"), vec![0xff, 0xfe]);
    assert!(matches!(read(&folder, &path("robot.urdf")).expect_err("no text").why, Why::NotText(_)));
}

#[test]
fn a_file_made_to_choke_the_reader_is_refused_at_once() {
    let why = |text: &str| urdf(text).expect_err("a crowded file").why;
    // entities in entities: a document type is refused as such
    let laughs = "<!DOCTYPE robot [<!ENTITY a 'ha'><!ENTITY b '&a;&a;&a;'>]><robot name='&b;'/>";
    assert!(matches!(why(laughs), Why::Xml(roxmltree::Error::DtdDetected)));
    // one element with a million attributes, which the parser would compare pair by pair
    let attributes = many(1_000_000, |number| format!(" a{number}=''"));
    assert!(matches!(
        why(&format!("<robot{attributes}/>")),
        Why::TooMany { what: "attributes in one element", .. }
    ));
    // a namespace for every depth, which the parser would copy inwards
    let spaces = many(10_000, |number| format!("<a xmlns:n{number}='u{number}'>"));
    assert!(matches!(why(&spaces), Why::TooMany { what: "namespaces", .. }));
    let nodes = "<a/>".repeat(500_000);
    assert!(matches!(why(&format!("<robot>{nodes}</robot>")), Why::TooMany { what: "elements", .. }));
    let links = many(5_000, |number| format!("<link name='{number}'/>"));
    assert!(matches!(
        why(&format!("<robot>{links}</robot>")),
        Why::Tree(TreeError::TooMany { what: "parts", .. })
    ));
    assert!(matches!(why(&" ".repeat((16 << 20) + 1)), Why::Folder(FolderError::TooLarge { .. })));
}

#[test]
fn a_long_namespace_that_all_elements_share_is_not_searched() {
    // each of many elements would search it for the name of xacro, which no such long one is
    let namespace = format!("{}xacro", "a".repeat(1 << 20));
    let links = many(1_000, |number| format!("<link name='l{number}'/>"));
    let error = urdf(&format!("<robot name='r' xmlns='{namespace}'>{links}</robot>")).expect_err("links without joints");
    assert!(matches!(error.why, Why::Tree(TreeError::TwoRoots { .. })), "{error}");
}

#[test]
fn a_banner_of_equal_signs_is_no_crowd() {
    let banner = "=".repeat(3_000);
    assert!(urdf(&format!("<!-- {banner} --><robot name='r'><link name='a'/></robot>")).is_ok());
}

#[test]
fn notes_have_a_limit_and_count_the_rest() {
    let odd = many(100, |number| format!("<odd{number}/>"));
    let notes = urdf(&format!("<robot name='r'><link name='a'/>{odd}</robot>")).expect("a robot").notes;
    assert_eq!((notes.list.len(), notes.left_out.get()), (64, 36));
}
