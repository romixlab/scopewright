//! SDF files with several models, and models in files of their own.

use crate::assert_place;
use crate::sdf::{drawn, joint, sdf, told};
use crate::urdf::path;
use sw_robot::{FolderError, Form, MemoryFolder, PathFlaw, Reading, RobotError, Why, read, read_model};

const X: [f64; 3] = [1.0, 0.0, 0.0];
const Z: [f64; 3] = [0.0, 0.0, 1.0];

const CONFIG: &str = "<model><name>Wheel</name><sdf version='1.5'>old.sdf</sdf><sdf version='1.9'>wheel-1_9.sdf</sdf>
    <sdf version='7.0'>new.sdf</sdf></model>";
const WHEEL: &str = "<sdf version='1.9'><model name='wheel'><pose>0 0 9 0 0 0</pose><link name='rim'><pose>0 0 0.1 0 0 0</pose>
    <visual name='v'><geometry><mesh><uri>model://wheel/rim.stl</uri></mesh></geometry></visual></link></model></sdf>";

/// Reads the first of these files from a folder `lab` that has them.
fn files(files: &[(&str, &str)]) -> Result<Reading, RobotError> {
    let mut folder = MemoryFolder::new(Some("lab".to_owned()));
    for (name, text) in files {
        folder.put(path(name), text.as_bytes().to_vec());
    }
    read(&folder, &path(files[0].0))
}

/// Reads a model `cart` with this in it from a folder that also has the model `wheel`.
fn cart(inside: &str) -> Result<Reading, RobotError> {
    let cart = format!("<sdf version='1.9'><model name='cart'>{inside}</model></sdf>");
    files(&[
        ("cart.sdf", &cart),
        ("wheel/model.config", CONFIG),
        ("wheel/wheel-1_9.sdf", WHEEL),
        ("wheel/rim.stl", ""),
    ])
}

/// Why an `<include>` with this in it is refused.
fn refused(inside: &str) -> Why {
    cart(&format!("<link name='bed'/><include>{inside}</include>")).expect_err(inside).why
}

#[test]
fn a_model_is_included_as_often_as_the_file_says() {
    let reading = cart(
        "<link name='bed'/>
        <include><uri>model://wheel</uri><name>left</name><pose>0 1 0 0 0 0</pose></include>
        <include><uri>model://wheel</uri><name>right</name><pose>0 -1 0 0 0 0</pose></include>
        <include><uri>model://wheel</uri></include>
        <joint name='l' type='revolute'><parent>bed</parent><child>left::rim</child><axis><xyz>0 1 0</xyz></axis></joint>
        <joint name='r' type='fixed'><parent>bed</parent><child>right</child></joint>
        <joint name='s' type='fixed'><parent>bed</parent><child>wheel::rim</child></joint>",
    )
    .expect("a cart");
    let robot = &reading.robot;
    assert_eq!((robot.parts().len(), robot.joints().len()), (4, 3));
    assert_place(drawn(robot, "left::rim"), [0.0, 1.0, 0.1], X, Z);
    assert_place(drawn(robot, "right::rim"), [0.0, -1.0, 0.1], X, Z);
    // without a pose of the include, that of the model counts
    assert_place(drawn(robot, "wheel::rim"), [0.0, 0.0, 9.1], X, Z);
    assert_eq!(joint(robot, "l").name.as_deref(), Some("l"));
    let rim = &robot.parts()[usize::from(robot.part("left::rim").expect("a rim").get())];
    assert!(matches!(&rim.shapes[0].form, Form::Mesh { path, .. } if path.as_str() == "wheel/rim.stl"));
    assert_eq!(told(&reading), Vec::<String>::new());
}

#[test]
fn a_model_that_is_merged_has_its_names_in_the_other() {
    let robot = cart(
        "<link name='bed'/><include merge='true'><uri>model://wheel</uri><pose>1 0 0 0 0 0</pose></include>
        <joint name='j' type='fixed'><parent>bed</parent><child>rim</child></joint>",
    )
    .expect("a cart")
    .robot;
    assert_place(drawn(&robot, "rim"), [1.0, 0.0, 0.1], X, Z);
}

#[test]
fn an_included_model_may_be_placed_by_a_frame_in_it() {
    let place = "<placement_frame>rim</placement_frame>";
    let include = |pose: &str| {
        cart(&format!(
            "<link name='bed'/><include><uri>model://wheel</uri>{place}{pose}</include>
            <joint name='j' type='fixed'><parent>bed</parent><child>wheel::rim</child></joint>"
        ))
    };
    let robot = include("<pose>0 0 2 0 0 0</pose>").expect("a cart").robot;
    assert_place(drawn(&robot, "wheel::rim"), [0.0, 0.0, 2.0], X, Z);
    assert!(matches!(include("").expect_err("no pose").why, Why::Missing { what: "pose" }));
}

#[test]
fn a_model_is_found_without_a_config_and_by_its_file() {
    let main = |uri: &str| format!("<sdf version='1.9'><model name='m'><include><uri>{uri}</uri></include></model></sdf>");
    let model = "<sdf version='1.6'><model name='arm'><link name='a'/></model></sdf>";
    for (uri, file) in [
        ("model://arm", "arm/model.sdf"),
        ("model://arm/", "arm/model.sdf"),
        ("model://arm/small.sdf", "arm/small.sdf"),
        // the folder is the package itself
        ("model://lab/parts", "parts/model.sdf"),
        ("model://lab/small.sdf", "small.sdf"),
    ] {
        let robot = files(&[("main.sdf", &main(uri)), (file, model)]).expect(uri).robot;
        assert!(robot.part("arm::a").is_some(), "{uri}: {robot:?}");
    }
}

#[test]
fn an_include_from_outside_the_folder_is_refused() {
    let flaw = |uri: &str| match refused(&format!("<uri>{uri}</uri>")) {
        Why::Path(why) => why.flaw,
        other => panic!("{uri}: {other:?}"),
    };
    assert_eq!(flaw("model://../wheel"), PathFlaw::Up);
    assert_eq!(flaw("model://wheel/../../wheel"), PathFlaw::Up);
    assert_eq!(flaw("model:///etc/passwd"), PathFlaw::Absolute);
    assert_eq!(flaw("model://"), PathFlaw::Empty);
    for uri in ["file:///wheel", "wheel", "https://example.org/wheel", "package://wheel"] {
        assert!(matches!(refused(&format!("<uri>{uri}</uri>")), Why::Needs { what } if what.contains(uri)), "{uri}");
    }
    let missing = refused("<uri>model://nothing</uri>");
    assert!(matches!(missing, Why::Named { path, why: FolderError::Missing } if path.as_str() == "nothing/model.sdf"));
    // what a config names is held to the same
    let config = "<model><sdf version='1.9'>../../secret.sdf</sdf></model>";
    let main = "<sdf version='1.9'><model name='m'><include><uri>model://arm</uri></include></model></sdf>";
    let error = files(&[("main.sdf", main), ("arm/model.config", config)]).expect_err("a path that goes up");
    assert_eq!(error.file.as_str(), "arm/model.config");
    assert!(matches!(error.why, Why::Path(why) if why.flaw == PathFlaw::Up));
}

#[test]
fn an_include_that_changes_the_model_is_refused() {
    let uri = "<uri>model://wheel</uri>";
    for tag in ["params", "joint", "frame"] {
        let why = refused(&format!("{uri}<{tag}/>"));
        assert!(matches!(&why, Why::Needs { what } if what.contains(tag)), "{why:?}");
    }
    assert!(matches!(refused("<name>x</name>"), Why::Missing { what: "uri" }));
    let reading = cart(&format!("<include>{uri}<plugin name='p'/></include>")).expect("a cart");
    assert_eq!(told(&reading), ["<plugin> is not read"]);
}

#[test]
fn includes_that_never_end_are_refused() {
    let ring = "<sdf version='1.9'><model name='m'><link name='a'/><include><uri>model://lab</uri></include></model></sdf>";
    let error = files(&[("model.sdf", ring)]).expect_err("a ring");
    assert!(matches!(error.why, Why::TooMany { what: "models in models", .. }), "{error}");

    // each of twelve files includes the next one twice
    let name = |at: usize| format!("m{at}/model.sdf");
    let file = |at: usize| {
        let next = at + 1;
        let twice = ["a", "b"]
            .map(|name| format!("<include><uri>model://m{next}</uri><name>{name}</name></include>"))
            .concat();
        let inside = if at < 12 { twice } else { String::new() };
        (name(at), format!("<sdf version='1.9'><model name='m'>{inside}<link name='l'/></model></sdf>"))
    };
    let all: Vec<_> = (0..=12).map(file).collect();
    let all: Vec<_> = all.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect();
    let error = files(&all).expect_err("thousands of models");
    assert!(matches!(error.why, Why::TooMany { what: "models", .. }), "{error}");

    // one long file many times
    let include = |at: usize| format!("<include><uri>model://long</uri><name>n{at}</name></include>");
    let main = format!("<sdf version='1.9'><model name='m'>{}</model></sdf>", (0..70).map(include).collect::<String>());
    let long = format!("<sdf version='1.9'><model name='l'><link name='a'/><!--{}--></model></sdf>", " ".repeat(1 << 20));
    let error = files(&[("main.sdf", &main), ("long/model.sdf", &long)]).expect_err("much to read");
    assert!(matches!(error.why, Why::TooMany { what: "bytes in all the models it includes", .. }), "{error}");
}

#[test]
fn of_several_models_one_is_read_and_the_others_are_named() {
    let text = "<sdf version='1.9'><world name='w'><physics/><light name='sun'/>
        <model name='one'><link name='a'/></model><model name='two'><link name='b'/></model>
        <include><uri>model://nowhere</uri></include></world></sdf>";
    let reading = sdf(text).expect("the first");
    assert_eq!(reading.robot.name(), Some("one"));
    let mut notes = told(&reading);
    notes.sort();
    let of = |name: &str| format!("the model {name} is not read; the file has several, and one is read");
    assert_eq!(
        notes,
        [
            "<light> is not read".to_owned(),
            "<physics> is not read".to_owned(),
            of("nowhere"),
            of("two")
        ]
    );

    let mut folder = MemoryFolder::new(None);
    folder.put(path("r.sdf"), text.as_bytes().to_vec());
    folder.put(path("r.urdf"), b"<robot name='one'><link name='a'/></robot>".to_vec());
    let robot = |file: &str, model: &str| read_model(&folder, &path(file), model).map(|reading| reading.robot);
    assert!(robot("r.sdf", "two").expect("the second").part("b").is_some());
    assert!(robot("r.urdf", "one").expect("the only one").part("a").is_some());
    for file in ["r.sdf", "r.urdf"] {
        let why = robot(file, "three").expect_err("no such model").why;
        assert!(matches!(&why, Why::Bad { value, .. } if value == "three"), "{why:?}");
    }
    let empty = sdf("<sdf version='1.9'><world name='w'/></sdf>").expect_err("no model").why;
    assert!(matches!(empty, Why::Missing { what: "a model" }));
}

#[test]
fn an_sdf_file_for_xacro_is_refused() {
    let text = "<sdf version='1.9' xmlns:xacro='http://www.ros.org/wiki/xacro'><model name='m'><xacro:arm/></model></sdf>";
    assert!(matches!(sdf(text).expect_err("xacro").why, Why::Xacro));
}
