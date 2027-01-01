//! `poses.ghost`, `poses.runs` and `poses.worst` through the gate (FILE-35): the arm of the tests of `poses` with setpoints, and
//! with a second recording, their largest errors made up and so known by number.
#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use crate::Bench;
use crate::data_files::put;
use crate::poses::{at, part, record};
use crate::session::{name, refused};
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, RunId, TimeRange};
use sw_capture::Tick;
use sw_poses::fixtures::{ARM, ARM_FILE};
use sw_poses_api::{
    GhostOf, JointErrorOwned, JointNameOwned, JointStateAt, JointValue, PoseErrorOwned, PoseRunOwned, Poses as _, WorstMomentOwned,
    WorstMomentsOwned, WorstSearchOwned,
};
use ww_api::prelude::MaxLen;

const MILLISECOND: i64 = 1_000_000;
/// The setpoint of the shoulder is told in turns, that of the lift as it is measured, and the elbow has none.
const CRANE: &str = r#"pose-set model="files/models/crane/crane.urdf" {
    joint shoulder track="arm/angle" unit=deg
    joint lift track="arm/height" unit=mm
    joint elbow track="arm/elbow" unit=deg
    ghost setpoint {
        joint shoulder track="arm/angle_told" unit=rev
        joint lift track="arm/height_told"
    }
}
"#;

fn turns(degrees: [f64; 5]) -> Vec<f64> {
    degrees.iter().map(|degrees| degrees / 360.0).collect()
}

/// The arm, recorded once a second from 10 s on. The shoulder is 2, 1, -7, 3 and 0 degrees from its setpoint, the lift 0, 10, 20,
/// 5 and -30 mm.
async fn with_setpoints(bench: &Bench) {
    let captures = bench.commands.captures();
    let clock = captures.file_clock(1);
    let tracks = [
        ("angle", vec![2.0, 11.0, 13.0, 33.0, 40.0]),
        ("angle_told", turns([0.0, 10.0, 20.0, 30.0, 40.0])),
        ("height", vec![100.0, 110.0, 120.0, 105.0, 70.0]),
        ("height_told", vec![100.0; 5]),
        ("elbow", vec![0.0, 90.0, 180.0, 270.0, 355.0]),
    ];
    captures.place_file(clock, Tick(10_000 * MILLISECOND)).expect("placed");
    record(bench, (1, clock), ("arm", 1), &tracks);
    put(bench, &Bench::person(), ARM, ARM_FILE).await;
    let text = MaxLen::new(CRANE.to_owned()).expect("short");
    bench.served.poses().write(&Bench::agent(), name("crane"), text).await.expect("a pose set");
}

/// A second recording of the arm, from 60 s on: the shoulder 1, 1, 1, 9 and 1 degrees further, the elbow 0, 0, 0, 0 and 350.
async fn with_second_run(bench: &Bench) {
    let captures = bench.commands.captures();
    let clock = captures.file_clock(2);
    let tracks = [
        ("angle", vec![3.0, 12.0, 14.0, 42.0, 41.0]),
        ("elbow", vec![0.0, 90.0, 180.0, 270.0, 5.0]),
    ];
    captures.place_file(clock, Tick(60_000 * MILLISECOND)).expect("placed");
    record(bench, (2, clock), ("arm", 1), &tracks);
}

/// The joint and its error in degrees or millimetres.
fn told(error: &JointErrorOwned) -> (&str, f64) {
    let off = match error.off {
        JointValue::Angle(angle) => angle.get().to_degrees(),
        JointValue::Length(length) => length.get() * 1_000.0,
        JointValue::Unknown(_) => panic!("neither an angle nor a length"),
    };
    (error.joint.as_str(), off)
}

#[track_caller]
fn is_off(error: Option<&JointErrorOwned>, (joint, off): (&str, f64)) {
    let (is, by) = told(error.expect("an error"));
    assert_eq!(is, joint);
    assert!((by - off).abs() < 1e-6, "{joint} is {by} off, not {off}");
}

#[track_caller]
fn is_worst(moment: Option<&WorstMomentOwned>, milliseconds: i64, error: (&str, f64)) {
    let moment = moment.expect("a largest error");
    assert_eq!(moment.at, at(milliseconds));
    is_off(Some(&moment.error), error);
}

async fn search(bench: &Bench, against: GhostOf, range: Option<(i64, i64)>, joints: &[&str]) -> WorstMomentsOwned {
    let joints: Vec<_> = joints.iter().map(|joint| JointNameOwned(part(joint))).collect();
    let search = WorstSearchOwned {
        name: name("crane"),
        against,
        range: range.map(|(start, end)| TimeRange { start: at(start), end: at(end) }),
        joints: MaxLen::new(joints).expect("few"),
    };
    bench.served.poses().worst(&Bench::agent(), search).await.expect("a search")
}

async fn runs(bench: &Bench) -> Vec<PoseRunOwned> {
    let runs = bench.served.poses().runs(&Bench::agent(), name("crane")).await.expect("listed");
    runs.runs.iter().cloned().collect()
}

#[tokio::test(start_paused = true)]
async fn a_ghost_stands_where_the_setpoints_are() {
    let bench = Bench::on_files();
    with_setpoints(&bench).await;
    let ghost = bench
        .served
        .poses()
        .ghost(&Bench::agent(), name("crane"), GhostOf::Setpoint, Some(at(12_300)))
        .await;
    let ghost = ghost.expect("a ghost");
    let angle = |nth: usize| match ghost.pose.joints[nth].state {
        JointStateAt::Held { value: JointValue::Angle(angle), .. } => angle.get().to_degrees(),
        other => panic!("no angle: {other:?}"),
    };
    assert!((angle(0) - 20.0).abs() < 1e-6, "its setpoint, in turns");
    assert!((angle(2) - 180.0).abs() < 1e-6, "the elbow has no setpoint: it stands as measured");
    assert_eq!(ghost.errors.len(), 2, "the elbow has no error");
    is_off(ghost.worst.turning.as_ref(), ("shoulder", -7.0));
    is_off(ghost.worst.sliding.as_ref(), ("lift", 20.0));
}

#[tokio::test(start_paused = true)]
async fn the_largest_error_from_the_setpoints_is_found() {
    let bench = Bench::on_files();
    with_setpoints(&bench).await;
    let all = search(&bench, GhostOf::Setpoint, None, &[]).await;
    is_worst(all.turning.as_ref(), 12_000, ("shoulder", -7.0));
    is_worst(all.sliding.as_ref(), 14_000, ("lift", -30.0));
    // a value holds from before the range on: the first moment is its start
    let part_of_it = search(&bench, GhostOf::Setpoint, Some((12_500, 13_500)), &[]).await;
    is_worst(part_of_it.turning.as_ref(), 12_500, ("shoulder", -7.0));
    is_worst(part_of_it.sliding.as_ref(), 12_500, ("lift", 20.0));
    let later = search(&bench, GhostOf::Setpoint, Some((13_000, 14_000)), &["shoulder"]).await;
    is_worst(later.turning.as_ref(), 13_000, ("shoulder", 3.0));
    assert_eq!(later.sliding, None, "the lift was not asked for");
    let before = search(&bench, GhostOf::Setpoint, Some((1_000, 9_000)), &[]).await;
    assert_eq!((before.turning, before.sliding), (None, None));
}

#[tokio::test(start_paused = true)]
async fn another_recording_is_compared_at_the_same_time_after_its_start() {
    let bench = Bench::on_files();
    with_setpoints(&bench).await;
    with_second_run(&bench).await;
    let runs = runs(&bench).await;
    let [first, second] = &runs[..] else {
        panic!("two recordings: {runs:?}")
    };
    assert_eq!((first.start, first.joints.get()), (at(10_000), 3));
    assert_eq!((second.start, second.joints.get()), (at(60_000), 2));
    let of = GhostOf::Run { shown: first.run, other: second.run };

    let ghost = bench
        .served
        .poses()
        .ghost(&Bench::agent(), name("crane"), of, Some(at(13_200)))
        .await
        .expect("a ghost");
    assert_eq!(ghost.pose.at, at(63_200), "the ghost has its own times");
    assert_eq!(ghost.errors.len(), 2, "the second recording has no lift");
    is_off(ghost.worst.turning.as_ref(), ("shoulder", -9.0));

    let all = search(&bench, of, None, &[]).await;
    // 355 degrees and 5 are 10 apart: the elbow turns without an end
    is_worst(all.turning.as_ref(), 14_000, ("elbow", -10.0));
    is_worst(search(&bench, of, None, &["shoulder"]).await.turning.as_ref(), 13_000, ("shoulder", -9.0));
    let back = GhostOf::Run { shown: second.run, other: first.run };
    is_worst(search(&bench, back, None, &["shoulder"]).await.turning.as_ref(), 63_000, ("shoulder", 9.0));
}

#[tokio::test(start_paused = true)]
async fn what_is_not_there_is_not_compared() {
    let bench = Bench::on_files();
    with_setpoints(&bench).await;
    let (poses, agent) = (bench.served.poses(), Bench::agent());
    let shown = runs(&bench).await[0].run;
    let other = RunId { record: [9; 16], nonce: 9 };
    let gone = poses.ghost(&agent, name("crane"), GhostOf::Run { shown, other }, Some(at(12_000))).await;
    assert_eq!(refused(gone), Some(PoseErrorOwned::Lookup { lookup: LookupError::UnknownTape }));
    let tail = WorstSearchOwned {
        name: name("crane"),
        against: GhostOf::Setpoint,
        range: None,
        joints: MaxLen::new(vec![JointNameOwned(part("tail"))]).expect("one"),
    };
    assert_eq!(refused(poses.worst(&agent, tail).await), Some(PoseErrorOwned::NotBound));
}

#[tokio::test(start_paused = true)]
async fn a_setpoint_is_named_and_taken_away_by_commands() {
    let bench = Bench::on_files();
    with_setpoints(&bench).await;
    let (poses, person) = (bench.served.poses(), Bench::person());
    let set = poses.get(&person, name("crane")).await.expect("there");
    let mut setpoint = set.setpoints[1].clone();
    poses.unbind_setpoint(&person, name("crane"), part("lift")).await.expect("it was there");
    assert_eq!(poses.get(&person, name("crane")).await.expect("there").setpoints.len(), 1);
    poses.bind_setpoint(&person, name("crane"), setpoint.clone()).await.expect("the lift is bound");
    assert_eq!(poses.get(&person, name("crane")).await.expect("there").setpoints, set.setpoints);
    setpoint.scale = set.setpoints[0].scale;
    let turned = poses.bind_setpoint(&person, name("crane"), setpoint.clone()).await;
    assert!(matches!(refused(turned), Some(PoseErrorOwned::BadBinding { .. })), "a lift does not turn");
    setpoint.joint = part("tail");
    assert_eq!(refused(poses.bind_setpoint(&person, name("crane"), setpoint).await), Some(PoseErrorOwned::NotBound));
}
