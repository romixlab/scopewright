//! The text of a pose set.
#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use super::fuzzed::check;
use sw_poses::text::{read, write};
use sw_poses_api::{
    NumberPickOwned, POSE_TEXT_MAX, PoseAmount, PoseErrorOwned, PoseUnit, Sense, TurnAxis, TurnDirection, TurnOrder, WorldUp,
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
