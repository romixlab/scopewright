//! `poses` through the gate (FILE-31): a made-up arm on two devices with two clocks, its pose at several times, what undoes,
//! and the text of a pose set.
#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use crate::data_files::put;
use crate::project::at as file_at;
use crate::session::{name, refused};
use crate::{Bench, WALL_ZERO};
use core::num::{NonZeroU16, NonZeroU32};
use eventfull_time::{ClockMap, MapSegment, Ratio64};
use std::path::Path;
use sw_api::Scopewright as _;
use sw_api_types::{CursorId, DataPathOwned, RunId, SessionSpan, SessionTime};
use sw_capture::{ClockKey, SeriesTrack, Tick, TrackHints};
use sw_poses::fixtures::{ARM, ARM_FILE, chain};
use sw_poses_api::{JointStateAt, JointValue, NoValue, PartAtOwned, PoseErrorOwned, PoseMomentOwned, Poses as _, ROBOT_NAME_MAX};
use sw_session_api::{History as _, Session as _};
use sw_session_clock::WALL_CLOCK;
use sw_view_api::View as _;
use ww_api::prelude::MaxLen;
use ww_si::{Count, IndexFrom1, Nanos};
use ww_tape::{Element, Magnitude};

const MILLISECOND: i64 = 1_000_000;
/// How far the clock of the device at the tip of the arm may be off.
const TIP_ERROR: Nanos<u64> = Nanos::new(250_000);
/// The arm turns its shoulder from one device, and its elbow and lift from another. The motor of the elbow turns the other way,
/// ten times for one turn of the joint.
const CRANE: &str = r#"pose-set model="files/models/crane/crane.urdf" {
    joint shoulder track="base/angle" unit=deg
    joint lift track="tip/height" unit=mm
    joint elbow track="tip/motor" unit=rev ratio=10.0 sign=-1 zero=(deg)5.0
}
"#;

pub(crate) fn at(milliseconds: i64) -> SessionTime {
    SessionTime::new(Nanos::new(milliseconds * MILLISECOND))
}

fn arm_path() -> DataPathOwned {
    DataPathOwned(MaxLen::new(ARM.to_owned()).expect("a short path"))
}

pub(crate) fn part(name: &str) -> MaxLen<String, ROBOT_NAME_MAX> {
    MaxLen::new(name.to_owned()).expect("short")
}

/// Records `tracks` of the device `role` as one run on the clock of a file: each a path and its samples, `rate` a second from
/// tick 0 of the clock on. The run is put on the timeline; a clock beside placed ones is placed before.
pub(crate) fn record(bench: &Bench, (nonce, clock): (u64, ClockKey), (role, rate): (&str, u32), tracks: &[(&str, Vec<f64>)]) -> RunId {
    let mut capture = bench.commands.captures().begin_file(nonce, clock, None).expect("a run");
    for (path, samples) in tracks {
        let shape = SeriesTrack {
            label: path,
            dimensions: &[("bus", path), ("device", role)],
            channels: NonZeroU16::MIN,
            element: Element::F64,
            rate: NonZeroU32::new(rate).expect("not 0"),
            scale: Magnitude::ONE,
        };
        let (_, mut writer) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
        writer.push_samples(samples).expect("written");
    }
    let run = capture.id();
    capture.close().expect("closed");
    bench.commands.captures().show(run).expect("the run shown");
    run
}

/// Ten samples: 0, `step`, twice `step` and so on.
fn ramp(step: f64) -> Vec<f64> {
    (0..10_u8).map(|sample| f64::from(sample) * step).collect()
}

/// The arm in the project of `bench`: the device at its base began at 10 s and tells the shoulder each second, 10 degrees more
/// each time; that at its tip began at 11.5 s and tells twice a second, the motor a turn more and the lift 100 mm.
async fn with_arm(bench: &Bench) {
    let captures = bench.commands.captures();
    let (base, tip) = (captures.file_clock(1), captures.file_clock(2));
    record(bench, (2, tip), ("tip", 2), &[("height", ramp(100.0)), ("motor", ramp(1.0))]);
    let long_before = i64::MIN / 2;
    let on_wall = captures.session().wall_zero().0 + 11_500 * MILLISECOND + long_before;
    let segment = MapSegment::new(Tick(long_before), None, Tick(on_wall), Ratio64::ONE, TIP_ERROR.get()).expect("an open range");
    let map = ClockMap::new(tip, WALL_CLOCK, vec![segment]).expect("a map");
    sw_session_clock::put_anchor(captures.store(), &map).expect("kept");
    record(bench, (1, base), ("base", 1), &[("angle", ramp(10.0))]);
    // this places the clock of the tip too
    captures.place_file(base, Tick(10_000 * MILLISECOND)).expect("placed");
    put(bench, &Bench::person(), ARM, ARM_FILE).await;
}

/// The arm, and the pose set `crane` on it.
pub(crate) async fn crane(bench: &Bench) {
    with_arm(bench).await;
    let text = MaxLen::new(CRANE.to_owned()).expect("short");
    bench.served.poses().write(&Bench::agent(), name("crane"), text).await.expect("a pose set");
}

async fn pose(bench: &Bench, milliseconds: i64) -> PoseMomentOwned {
    let told = bench.served.poses().pose(&Bench::agent(), name("crane"), Some(at(milliseconds))).await;
    told.expect("a pose")
}

/// The value of joint `nth`, in degrees or millimetres, its age in milliseconds, and by how much it is beyond a limit.
fn held(moment: &PoseMomentOwned, nth: usize) -> (f64, i64, Option<f64>) {
    let number = |value| match value {
        JointValue::Angle(angle) => angle.get().to_degrees(),
        JointValue::Length(length) => length.get() * 1_000.0,
        JointValue::Unknown(_) => panic!("neither an angle nor a length"),
    };
    match moment.joints[nth].state {
        JointStateAt::Held { value, beyond, taken } => (number(value), taken.age.get() / MILLISECOND, beyond.map(number)),
        other => panic!("{} has no value: {other:?}", moment.joints[nth].joint.as_str()),
    }
}

fn is_near(one: f64, other: f64) -> bool {
    (one - other).abs() < 1e-6
}

#[tokio::test(start_paused = true)]
async fn an_arm_on_two_clocks_stands_right_at_several_times() {
    let bench = Bench::on_files();
    crane(&bench).await;
    // the time, then the shoulder, the lift and the elbow, each with the age of its sample
    for (time, wanted) in [
        (11_500, [(10.0, 500), (0.0, 0), (5.0, 0)]),
        (12_750, [(20.0, 750), (200.0, 250), (-67.0, 250)]),
        (13_000, [(30.0, 0), (300.0, 0), (-103.0, 0)]),
        (13_499, [(30.0, 499), (300.0, 499), (-103.0, 499)]),
    ] {
        let moment = pose(&bench, time).await;
        for (nth, (value, age)) in wanted.into_iter().enumerate() {
            let (is, is_aged, beyond) = held(&moment, nth);
            assert!(is_near(is, value), "joint {nth} at {time} ms is {is}, not {value}");
            assert_eq!((is_aged, beyond), (age, None), "joint {nth} at {time} ms");
        }
        let oldest = wanted.iter().map(|(_, age)| *age).max().expect("three joints");
        assert_eq!(moment.oldest, Some(SessionSpan::new(oldest * MILLISECOND)));
        assert_eq!((moment.clock_error, moment.unsure, moment.unbound), (Some(TIP_ERROR), Count::new(0), Count::new(0)));
    }

    let hand = bench.served.poses().part(&Bench::person(), name("crane"), part("hand"), Some(at(12_750))).await;
    let Ok(PartAtOwned::Known { x, y, z, .. }) = hand else {
        panic!("the hand has a place: {hand:?}")
    };
    let (shoulder, forearm) = (20.0_f64.to_radians(), (20.0_f64 - 67.0).to_radians());
    assert!(is_near(x.get(), shoulder.cos() + 0.5 * forearm.cos()), "{x:?}");
    assert!(is_near(y.get(), shoulder.sin() + 0.5 * forearm.sin()), "{y:?}");
    assert!(is_near(z.get(), 0.2), "{z:?}");
}

#[tokio::test(start_paused = true)]
async fn of_two_recordings_of_one_time_that_on_top_of_the_timeline_counts() {
    let bench = Bench::on_files();
    crane(&bench).await;
    let captures = bench.commands.captures();
    // the base twice more, with samples at the same times as the first
    let again = |nonce: u64, angle: f64| {
        let clock = captures.file_clock(nonce);
        captures.place_file(clock, Tick(10_000 * MILLISECOND)).expect("placed");
        record(&bench, (nonce, clock), ("base", 1), &[("angle", vec![angle; 10])])
    };
    let runs = [(again(3, 70.0), 70.0), (again(4, 40.0), 40.0)];
    assert!(is_near(held(&pose(&bench, 12_000).await, 0).0, 40.0), "the last put there");
    // either way round, so that the order of their ids decides nothing
    for (run, angle) in runs {
        captures.show(run).expect("the run shown");
        let (is, ..) = held(&pose(&bench, 12_000).await, 0);
        assert!(is_near(is, angle), "it is {is}, not {angle}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_joint_without_a_sample_says_so_and_one_out_of_its_limits_is_marked() {
    let bench = Bench::on_files();
    crane(&bench).await;
    let early = pose(&bench, 11_000).await;
    assert!(is_near(held(&early, 0).0, 10.0));
    for nth in [1, 2] {
        assert_eq!(early.joints[nth].state, JointStateAt::NoValue { why: NoValue::BeforeFirst });
    }
    assert_eq!(early.clock_error, Some(Nanos::new(0)), "the other clock has no part in it");
    let hand = bench.served.poses().part(&Bench::agent(), name("crane"), part("hand"), Some(at(11_000))).await;
    assert_eq!(hand.expect("the robot has a hand"), PartAtOwned::NoJoint { joint: part("lift") });

    let (lift, _, beyond) = held(&pose(&bench, 14_250).await, 1);
    assert!(is_near(lift, 500.0), "it stays as it is: {lift}");
    assert!(beyond.is_some_and(|beyond| is_near(beyond, 100.0)), "over its 400 mm by {beyond:?}");

    let late = pose(&bench, 18_000).await;
    assert!(is_near(held(&late, 0).0, 80.0));
    assert_eq!(late.joints[2].state, JointStateAt::NoValue { why: NoValue::Ended });

    let other = CRANE.replace("tip/motor", "tip/none").replace("joint lift", "joint tail");
    let text = MaxLen::new(other).expect("short");
    bench
        .served
        .poses()
        .write(&Bench::person(), name("crane"), text)
        .await
        .expect("a text may name what is not there");
    let lost = pose(&bench, 13_000).await;
    assert_eq!(lost.joints[1].state, JointStateAt::NoValue { why: NoValue::NoJoint });
    assert_eq!(lost.joints[2].state, JointStateAt::NoValue { why: NoValue::NoTrack });
    assert_eq!(lost.unbound, Count::new(1), "nothing moves the lift");
}

#[tokio::test(start_paused = true)]
async fn the_pose_follows_the_playhead_without_a_time() {
    let bench = Bench::on_files();
    crane(&bench).await;
    let person = Bench::person();
    let view = bench.served.view();
    view.set_cursor(&person, CursorId::Playhead, Some(at(13_000))).await.expect("the person moves it");
    let told = bench.served.poses().pose(&person, name("crane"), None).await.expect("a pose");
    assert_eq!(told, pose(&bench, 13_000).await);
}

#[tokio::test(start_paused = true)]
async fn each_change_of_a_pose_set_is_undone_by_itself() {
    let bench = Bench::on_files();
    with_arm(&bench).await;
    let (poses, person, session) = (bench.served.poses(), Bench::person(), bench.served.session());
    poses.make(&person, name("crane"), arm_path()).await.expect("made");
    assert_eq!(refused(poses.make(&person, name("crane"), arm_path()).await), Some(PoseErrorOwned::Taken));
    let wanted = sw_poses::text::read(CRANE).expect("a pose set");
    for binding in wanted.joints.iter() {
        poses.bind(&person, name("crane"), binding.clone()).await.expect("bound");
    }
    assert_eq!(poses.get(&person, name("crane")).await.expect("there"), wanted);
    assert!(session.current(&person).await.expect("a session").unsaved);
    let first = poses.robot(&person, name("crane"), IndexFrom1::try_new(1).expect("from 1")).await.expect("a robot");
    assert_eq!(
        (first.joints[0].number.get(), first.joints[0].name.as_str(), first.joints[0].is_bound),
        (1, "shoulder", true)
    );

    poses.unbind(&person, name("crane"), part("lift")).await.expect("taken away");
    assert_eq!(poses.get(&person, name("crane")).await.expect("there").joints.len(), 2);
    session.history().undo(&person).await.expect("one step");
    assert_eq!(poses.get(&person, name("crane")).await.expect("there"), wanted);

    poses.remove(&person, name("crane")).await.expect("removed");
    assert_eq!(refused(poses.get(&person, name("crane")).await), Some(PoseErrorOwned::NoSet));
    session.history().undo(&person).await.expect("one step");
    assert_eq!(poses.get(&person, name("crane")).await.expect("back"), wanted);
}

#[tokio::test(start_paused = true)]
async fn a_text_taken_out_makes_the_same_pose_set() {
    let bench = Bench::on_files();
    crane(&bench).await;
    let (poses, agent) = (bench.served.poses(), Bench::agent());
    let binding = sw_poses::text::read(CRANE).expect("a pose set").joints[0].clone();
    // a change writes the text anew
    poses.bind(&agent, name("crane"), binding).await.expect("bound");
    let text = poses.text(&agent, name("crane")).await.expect("its text");
    poses.write(&agent, name("other"), text).await.expect("made from it");
    let (one, other) = (poses.get(&agent, name("crane")).await, poses.get(&agent, name("other")).await);
    assert_eq!(one.expect("there"), other.expect("there"));
    let sets = poses.list(&agent).await.expect("listed").sets;
    assert_eq!(sets.iter().map(|set| set.name.as_str()).collect::<Vec<_>>(), ["crane", "other"]);
    let bad = poses.write(&agent, name("crane"), MaxLen::new("pose-set".to_owned()).expect("short")).await;
    assert!(matches!(refused(bad), Some(PoseErrorOwned::BadText { .. })));
}

#[tokio::test(start_paused = true)]
async fn sixty_four_joints_are_read_in_one_go() {
    let bench = Bench::on_files();
    let captures = bench.commands.captures();
    let clock = captures.file_clock(1);
    let paths: Vec<String> = (1..=64).map(|joint| format!("m{joint}")).collect();
    let tracks: Vec<_> = paths.iter().zip(1_u8..).map(|(path, joint)| (path.as_str(), ramp(f64::from(joint)))).collect();
    record(&bench, (1, clock), ("arm", 1), &tracks);
    captures.place_file(clock, Tick(0)).expect("placed");
    put(&bench, &Bench::person(), "files/chain.urdf", &chain(64)).await;
    let joints: String = (1..=64).map(|joint| format!("joint j{joint} track=\"arm/m{joint}\" unit=deg\n")).collect();
    let text = MaxLen::new(format!("pose-set model=\"files/chain.urdf\" {{\n{joints}}}")).expect("short");
    bench.served.poses().write(&Bench::agent(), name("crane"), text).await.expect("a pose set");
    let moment = pose(&bench, 2_500).await;
    assert_eq!(moment.joints.len(), 64);
    for (nth, joint) in (1_u8..=64).enumerate() {
        let (is, age, _) = held(&moment, nth);
        assert!(is_near(is, 2.0 * f64::from(joint)), "joint {joint} is {is}");
        assert_eq!(age, 500);
    }
}

#[tokio::test(start_paused = true)]
async fn a_project_of_an_older_version_opens_and_takes_a_pose_set() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let file = folder.path().join("0.37.wwt");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/project-0.37.wwt"), &file).expect("copied");
    let bench = Bench::on_files_at([2; 16], WALL_ZERO);
    let (poses, person) = (bench.served.poses(), Bench::person());
    bench.served.session().open(&person, file_at(&file)).await.expect("opened");
    assert!(poses.list(&person).await.expect("listed").sets.is_empty());
    put(&bench, &person, ARM, ARM_FILE).await;
    poses.make(&person, name("crane"), arm_path()).await.expect("made");
    assert_eq!(poses.list(&person).await.expect("listed").sets.len(), 1);
}
