//! The text of a pose set.
#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use super::fuzzed::check;
use sw_poses::bound::{as_binding, bind_setpoint, scale_of, unbind, unbind_setpoint};
use sw_poses::text::{read, write};
use sw_poses_api::{
    ArrowShows, NumberPickOwned, POSE_TEXT_MAX, PoseAmount, PoseErrorOwned, PoseUnit, Sense, TurnAxis, TurnDirection, TurnOrder, WorldUp,
};
use ww_si::{Count, Index};

const CRANE: &str = r#"pose-set model="files/models/crane/crane.urdf" {
    base track="crane/imu.attitude" order=wxyz direction=body-to-world world=z-down {
        fields "q.w" "q.x" "q.y" "q.z"
        mount roll=(deg)180.0 pitch=(rad)0.0 yaw=(rad)0.0
    }
    joint "shoulder" track="crane/motor1.position" unit=rev ratio=9.0 sign=-1 zero=(deg)12.4
    joint "lift" track="crane/encoder" channel=2 unit=mm
    joint "elbow" track="crane/motor2.state" field="msg.angle" unit=count counts-per-turn=4096
}
"#;

#[test]
fn a_text_reads_as_it_says_and_is_written_the_same() {
    let set = read(CRANE).expect("a pose set");
    assert_eq!(write(&set).as_deref(), Ok(CRANE));
    let [shoulder, lift, elbow] = &set.joints[..] else {
        panic!("three joints")
    };
    assert_eq!((shoulder.source.role.0.as_str(), shoulder.source.path.as_str()), ("crane", "motor1.position"));
    assert_eq!((shoulder.unit, shoulder.ratio, shoulder.sense), (Some(PoseUnit::Turn), 9.0, Sense::Against));
    assert_eq!(shoulder.zero, PoseAmount { number: 12.4, unit: PoseUnit::Degree });
    assert_eq!(lift.number, NumberPickOwned::Channel(Index::new(2)));
    assert_eq!(elbow.counts_per_turn, Some(Count::new(4096)));
    let base = set.base.as_ref().expect("a base");
    assert_eq!(
        (base.order, base.direction, base.world),
        (TurnOrder::Wxyz, TurnDirection::BodyToWorld, WorldUp::ZDown)
    );
}

#[test]
fn what_a_text_leaves_out_has_one_meaning() {
    let set = read("pose-set model=\"files/a.urdf\" { joint a track=\"arm/m1\" }").expect("a pose set");
    let joint = &set.joints[0];
    assert_eq!((joint.unit, joint.ratio, joint.sense, joint.zero.number), (None, 1.0, Sense::With, 0.0));
    assert_eq!(joint.number, NumberPickOwned::Whole);
}

#[test]
fn names_with_quotes_and_letters_nobody_sees_come_back() {
    let mut set = read(CRANE).expect("a pose set");
    let odd = "a \"b\" \\ {c} /*\n\t\u{202e}\u{e9}";
    set.joints[0].joint = ww_api::prelude::MaxLen::new(odd.to_owned()).unwrap();
    let text = write(&set).unwrap();
    assert!(!text.contains('\u{202e}'), "it is written by its number");
    assert_eq!(read(&text), Ok(set));
}

#[test]
fn angles_name_their_axes() {
    let text =
        "pose-set model=\"files/a.urdf\" { base track=\"arm/imu\" channel=0 order=moving-zyx unit=deg direction=world-to-body world=z-up }";
    let base = read(text).expect("a pose set").base.expect("a base");
    let zyx = TurnOrder::Moving { first: TurnAxis::Z, second: TurnAxis::Y, third: TurnAxis::X };
    assert_eq!((base.order, base.unit), (zyx, Some(PoseUnit::Degree)));
}

const GHOST: &str = r#"pose-set model="files/a.urdf" {
    joint "a" track="arm/m1" unit=rev ratio=9.0 sign=-1 zero=(deg)12.4
    joint "b" track="arm/m2" unit=mm
    ghost setpoint {
        joint "b" track="arm/told" field="lift"
        joint "a" track="arm/told" field="angle" unit=deg ratio=1.0
    }
}
"#;

#[test]
fn a_setpoint_counts_as_the_measured_number_or_by_its_own_words() {
    let set = read(GHOST).expect("a pose set");
    assert_eq!(write(&set).as_deref(), Ok(GHOST));
    let [lift, angle] = &set.setpoints[..] else {
        panic!("two setpoints")
    };
    assert_eq!(lift.scale, None);
    let lift = as_binding(&set, lift).expect("its joint is bound");
    assert_eq!((lift.unit, lift.source.path.as_str()), (Some(PoseUnit::Millimetre), "told"));
    let angle = as_binding(&set, angle).expect("its joint is bound");
    // one word of its own, and nothing is taken from the measured joint
    assert_eq!((angle.unit, angle.ratio, angle.sense), (Some(PoseUnit::Degree), 1.0, Sense::With));
    assert_eq!(angle.zero.number, 0.0);
}

#[test]
fn a_setpoint_goes_with_its_joint_and_a_scale_that_says_nothing_stays_one() {
    let mut set = read(GHOST).expect("a pose set");
    set.setpoints[0].scale = Some(scale_of(&read("pose-set model=\"files/a.urdf\" { joint a track=\"arm/m1\" }").unwrap().joints[0]));
    assert_eq!(read(&write(&set).expect("a text")), Ok(set.clone()), "a scale of its own is not lost");
    unbind(&mut set, "b").expect("it was bound");
    assert_eq!(set.setpoints.iter().map(|setpoint| setpoint.joint.as_str()).collect::<Vec<_>>(), ["a"]);
    let gone = set.setpoints[0].clone();
    unbind_setpoint(&mut set, "a").expect("it was there");
    assert_eq!(unbind_setpoint(&mut set, "a"), Err(PoseErrorOwned::NotBound));
    bind_setpoint(&mut set, gone).expect("its joint is bound");
    assert_eq!(set.setpoints.len(), 1);
}

#[test]
fn a_wrong_ghost_is_refused() {
    let ghost = |words: &str| format!("pose-set model=\"files/a.urdf\" {{\njoint a track=\"arm/m1\" unit=deg\n{words}\n}}");
    for words in [
        "ghost",
        "ghost other { }",
        "ghost setpoint extra",
        "ghost setpoint { base track=\"arm/imu\" }",
        "ghost setpoint { joint b track=\"arm/m1\" }",
        "ghost setpoint { joint a track=\"arm/m1\"; joint a track=\"arm/m2\" }",
        "ghost setpoint { joint a track=\"arm/m1\" ratio=0 }",
        "ghost setpoint; ghost setpoint",
    ] {
        assert_eq!(refused(&ghost(words)).0, 3, "{words}");
    }
}

const SHOWN: &str = r#"pose-set model="files/a.urdf" {
    joint "a" track="arm/m1" unit=rev
    arrow force part="hand" unit="N" {
        x track="arm/ft" field="fx"
        z track="arm/ft" field="fz" sign=-1
    }
    arrow force joint="lift" frame=world {
        axis track="arm/load"
    }
    arrow torque joint="a" {
        axis track="arm/torque" channel=1
    }
    arrow-scale force=(m)0.002 torque=(m)0.1
    colour "temperature" low=20.0 high=80.5 unit="°C" {
        part "upper" track="arm/t1"
        part "hand" track="arm/t2" field="motor"
    }
    trace part="hand" x=(m)0.1 span=(s)2.5
}
"#;

#[test]
fn arrows_colours_and_a_path_come_back_as_they_were() {
    let set = read(SHOWN).expect("a pose set");
    let written = write(&set).expect("a text");
    assert_eq!(written, SHOWN);
    assert_eq!(read(&written), Ok(set.clone()));
    let [push, weight, twist] = &set.arrows[..] else {
        panic!("three arrows")
    };
    assert_eq!((push.shows, push.lanes.len(), push.lanes[1].sense), (ArrowShows::Force, 2, Sense::Against));
    assert_eq!((weight.shows, weight.lanes[0].axis), (ArrowShows::ForceInWorld, None));
    assert_eq!((twist.shows, twist.unit.as_str()), (ArrowShows::Torque, ""));
    assert_eq!(set.arrow_scale.force.get(), 0.002);
    let colour = set.colour.as_ref().expect("a quantity");
    assert_eq!((colour.name.as_str(), colour.low, colour.high, colour.parts.len()), ("temperature", 20.0, 80.5, 2));
    let trace = set.trace.as_ref().expect("a path");
    assert_eq!((trace.point.x.get(), trace.point.y.get(), trace.span.get()), (0.1, 0.0, 2_500_000_000));
}

#[test]
fn a_path_goes_back_5_seconds_where_nobody_says() {
    let set = read("pose-set model=\"files/a.urdf\" { trace part=hand }").expect("a pose set");
    assert_eq!(set.trace.expect("a path").span.get(), 5_000_000_000);
}

#[test]
fn a_wrong_arrow_colour_or_path_is_refused_with_its_line() {
    let set = |words: &str| format!("pose-set model=\"files/a.urdf\" {{\n{words}\n}}");
    for words in [
        "arrow",
        "arrow push joint=a { x track=\"arm/f\" }",
        "arrow force { x track=\"arm/f\" }",
        "arrow force joint=a part=b { x track=\"arm/f\" }",
        "arrow force joint=a",
        "arrow force joint=a { w track=\"arm/f\" }",
        "arrow force joint=a { x track=\"arm/f\"; x track=\"arm/g\" }",
        "arrow force joint=a unit=Nm { x track=\"arm/f\" }",
        "arrow torque joint=a { x track=\"arm/f\" }",
        "arrow torque part=a { axis track=\"arm/f\" }",
        "arrow torque joint=a frame=world { axis track=\"arm/f\" }",
        "arrow force joint=a { x track=\"arm/f\" }; arrow force joint=a frame=world { x track=\"arm/f\" }",
        "arrow-scale force=(mm)0",
        "arrow-scale force=(deg)10",
        "colour low=0 high=1",
        "colour t low=1 high=1",
        "colour t low=0",
        "colour t low=0 high=1 { joint a track=\"arm/t\" }",
        "colour t low=0 high=1 { part a track=\"arm/t\"; part a track=\"arm/u\" }",
        "colour t low=0 high=1; colour u low=0 high=1",
        "trace",
        "trace part=a span=(s)0",
        "trace part=a span=(s)3601",
        "trace part=a span=5",
        "trace part=a x=(deg)5",
        "trace part=a; trace part=b",
    ] {
        assert_eq!(refused(&set(words)).0, 2, "{words}");
    }
    let many: String = (0..17).map(|nth| format!("arrow force part=p{nth} {{ x track=\"arm/f\" }}\n")).collect();
    assert_eq!(refused(&set(&many)).0, 18, "a set binds at most 16 arrows");
}

/// The line and the column at which `text` is refused, and why.
fn refused(text: &str) -> (u32, u32, String) {
    match read(text) {
        Err(PoseErrorOwned::BadText { line, column, why }) => (line.get(), column.get(), why.to_string()),
        other => panic!("{text} is not refused: {other:?}"),
    }
}

#[test]
fn a_wrong_word_is_told_with_its_place() {
    let joint = |words: &str| format!("pose-set model=\"files/a.urdf\" {{\n    joint a track=\"arm/m1\" {words}\n}}");
    let (line, column, why) = refused(&joint("untis=deg"));
    assert_eq!((line, column), (2, 28));
    assert!(why.contains("untis") && why.contains("unit"), "{why}");
    for words in [
        "unit=volt",
        "ratio=0",
        "ratio=-9",
        "sign=2",
        "zero=12.4",
        "zero=(count)3",
        "unit=mm zero=(deg)3",
        "unit=count",
        "field=a channel=1",
        "unit=deg unit=rad",
        "extra",
        "{ joint b }",
        "channel=-1",
        "counts-per-turn=0",
        "unit=deg counts-per-turn=5",
    ] {
        assert_eq!(refused(&joint(words)).0, 2, "{words}");
    }
    for text in [
        "",
        "pose",
        "pose-set",
        "pose-set model=\"files/a.urdf\"; pose-set model=\"files/a.urdf\"",
        "pose-set model=\"files/a.urdf\" { joint a track=m1 }",
        "pose-set model=\"files/a.urdf\" { joint a track=\"arm/m1\"; joint a track=\"arm/m2\" }",
        "pose-set model=\"files/a.urdf\" { base track=\"arm/imu\" channel=0 order=wxyz world=z-up }",
        "pose-set model=\"files/a.urdf\" { base track=\"arm/imu\" channel=0 order=fixed-xxy direction=body-to-world world=z-up }",
        "pose-set model=\"files/a.urdf\" { ghost track=\"arm/m1\" }",
    ] {
        refused(text);
    }
}

#[test]
fn a_text_beyond_a_limit_is_refused_before_it_is_parsed() {
    assert!(refused(&" ".repeat(POSE_TEXT_MAX + 1)).2.contains("64 KiB"));
    assert!(refused(&"a {".repeat(5_000)).2.contains("more than 32"));
    assert!(refused(&"/*".repeat(5_000)).2.contains("more than 32"));
    let joints: String = (0..129).map(|joint| format!("joint j{joint} track=\"arm/m1\"\n")).collect();
    let (line, _, why) = refused(&format!("pose-set model=\"files/a.urdf\" {{\n{joints}}}"));
    assert_eq!(line, 130, "{why}");
}

/// The corpus of the fuzz target `pose_text`.
#[test]
fn the_corpus_still_holds() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fuzz/corpus/pose_text");
    let mut read = 0_usize;
    for file in std::fs::read_dir(folder).expect("the corpus is in git") {
        read += usize::from(check(&std::fs::read(file.unwrap().path()).unwrap()));
    }
    assert!(read >= 2, "some of the corpus are pose sets");
}
