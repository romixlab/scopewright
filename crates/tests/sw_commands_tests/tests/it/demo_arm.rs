//! `session.demo` with `RobotArm` (PLAT-87): the made arm opens with its joints bound, its measured pose on its setpoints before
//! the encoder of the elbow loses a step and apart from them after, and the playhead on that moment. The sensor on its hand says
//! its turn.

use crate::Bench;
use crate::session::name;
use sw_api::Scopewright as _;
use sw_api_types::{DataPlaceOwned, SessionTime, WidgetSourceOwned};
use sw_capture::eventfull_store::Catalogue;
use sw_demo::{arm, imu};
use sw_layouts_api::Layouts as _;
use sw_poses::ROBOT_VIEW;
use sw_poses_api::{GhostOf, JointValue, Poses as _};
use sw_session_api::{DemoKind, Session as _, Tapes as _};
use sw_track_reads::NoNumbers;
use sw_turns::TurnAt;
use sw_view_api::View as _;
use wire_weaver::CallContext;
use ww_si::{Micros, Nanos};

const MILLISECOND: i64 = 1_000_000;
/// A sample of a joint.
const SAMPLE: i64 = 10 * MILLISECOND;

/// Where the playhead of the project of `cx` is.
async fn playhead(bench: &Bench, cx: &CallContext) -> SessionTime {
    let view = bench.served.view().get(cx).await.expect("readable");
    view.cursors.playhead.expect("the demo puts the playhead")
}

/// How far each joint is measured from its setpoint `after` the playhead, in degrees, with its name.
async fn errors(bench: &Bench, cx: &CallContext, after: i64) -> Vec<(String, f64)> {
    let at = SessionTime::new(Nanos::new(playhead(bench, cx).await.raw() + after));
    let ghost = bench.served.poses().ghost(cx, name(arm::POSE_SET), GhostOf::Setpoint, Some(at)).await;
    let ghost = ghost.expect("the joints are bound, each with its setpoint");
    let told = ghost.errors.iter().map(|error| match error.off {
        JointValue::Angle(angle) => (error.joint.to_string(), angle.get().to_degrees()),
        other => panic!("{} turns, and is told as {other:?}", error.joint.as_str()),
    });
    told.collect()
}

/// Asserts that each joint is on its setpoint `after` the playhead, but for the elbow `elbow` degrees off.
async fn is_off(bench: &Bench, cx: &CallContext, after: i64, elbow: f64) {
    let errors = errors(bench, cx, after).await;
    let mut names: Vec<_> = errors.iter().map(|(joint, _)| joint.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["elbow", "shoulder", "turn"], "every joint of the arm is bound");
    for (joint, off) in &errors {
        let expected = if joint == arm::LOST_JOINT { elbow } else { 0.0 };
        assert!(
            (off - expected).abs() < 1e-3,
            "{joint} is {off} degrees off {after} ns after the playhead, not {expected}"
        );
    }
}

/// The arm is on its setpoints until the sample before the playhead, and its elbow off them from the playhead to the end.
async fn loses_its_step_at_the_playhead(bench: &Bench, cx: &CallContext) {
    let lost = arm::LOST_STEP.get();
    for before in [-4_900 * MILLISECOND, -1_000 * MILLISECOND, -SAMPLE] {
        is_off(bench, cx, before, 0.0).await;
    }
    for after in [0, SAMPLE, 1_000 * MILLISECOND, 2_900 * MILLISECOND] {
        is_off(bench, cx, after, lost).await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_robot_demo_opens_on_the_lost_step_with_its_robot() {
    let bench = Bench::new();
    bench.commands.set_widget_kinds([ROBOT_VIEW.to_owned()]);
    let session = bench.served.session();
    let person = Bench::person();
    let id = session.demo(&person, Some(DemoKind::RobotArm)).await.expect("the demo opens");
    assert_eq!(session.current(&person).await.expect("readable").id, id, "the person is on it");
    assert!(bench.commands.is_demo(id));
    let open: Vec<_> = session.list(&person).await.expect("readable").iter().map(|info| info.id).collect();
    assert_eq!(open, [id], "the empty session left closed");

    let tapes = session.tapes().list(&person).await.expect("readable");
    let [tape] = tapes.as_slice() else { panic!("one tape: {tapes:?}") };
    let [run] = tape.runs.as_slice() else {
        panic!("one recording: {tape:?}")
    };
    let into = playhead(&bench, &person).await.raw() - run.start.raw();
    assert_eq!(into, i64::from(arm::LOST_AT.get()) * 1_000, "the playhead is on the lost step");
    loses_its_step_at_the_playhead(&bench, &person).await;

    let widgets = bench.served.layouts().widgets(&person).await.expect("readable").into_inner();
    let robot = widgets.iter().find(|widget| widget.kind.as_str() == ROBOT_VIEW).expect("the Robot view is open");
    let Some(WidgetSourceOwned::Data(data)) = &robot.source else {
        panic!("on a pose set: {robot:?}")
    };
    assert_eq!(data.place, DataPlaceOwned::Project);
    assert_eq!(data.path.0.as_str(), "files/poses/arm.kdl");
}

/// The numbers of the sensor are a turn by the project itself, and where its samples are lost there is none.
#[tokio::test(start_paused = true)]
async fn the_sensor_of_the_robot_demo_says_how_it_is_turned() {
    let bench = Bench::new();
    let session = bench.served.session();
    let person = Bench::person();
    let id = session.demo(&person, Some(DemoKind::RobotArm)).await.expect("the demo opens");
    let mut lanes = Catalogue::new();
    lanes.refresh(bench.commands.captures().store(), &[]).expect("the store reads");
    let track = lanes
        .tracks()
        .facts()
        .find(|lane| lane.label == imu::NAME)
        .map(|lane| lane.id)
        .expect("the sensor's track");
    let says = bench.commands.convention_of(id, track).expect("open").expect("its numbers are a turn");
    assert_eq!(says.words(), "wxyz, body to world, Z up");

    let lost_step = playhead(&bench, &person).await.raw() - i64::from(arm::LOST_AT.get()) * 1_000;
    let turned = |at: Micros<u32>| {
        let at = SessionTime::new(Nanos::new(lost_step + i64::from(at.get()) * 1_000));
        bench.commands.turn_at(id, &says, at).expect("open").expect("the project reads")
    };
    for at in [0, 1_000_000, 2_960_000, 3_400_000, 7_960_000].map(Micros::new) {
        let TurnAt::Held(stands) = turned(at) else {
            panic!("no turn at {at:?}: {:?}", turned(at))
        };
        let wanted = imu::turn(at).map(f64::from);
        assert!(
            stands.numbers.iter().zip(wanted).all(|(part, wanted)| (part - wanted).abs() < 1e-6),
            "at {at:?}: {stands:?}"
        );
    }
    assert_eq!(turned(Micros::new(3_200_000)), TurnAt::Missing(NoNumbers::Gap), "its samples are lost there");
    assert_eq!(bench.commands.next_steps(id).undo, None, "what the numbers mean is the demo's own, nothing to undo");
}

/// An agent does the same by the command, in a process that draws no Robot view.
#[tokio::test(start_paused = true)]
async fn an_agent_opens_the_robot_demo_without_a_view() {
    let bench = Bench::new();
    let session = bench.served.session();
    let agent = Bench::agent();
    let id = session.demo(&agent, Some(DemoKind::RobotArm)).await.expect("the demo opens");
    session.attach(&agent, id).await.expect("its own project");
    loses_its_step_at_the_playhead(&bench, &agent).await;
    let widgets = bench.served.layouts().widgets(&agent).await.expect("readable").into_inner();
    assert!(widgets.iter().all(|widget| widget.kind.as_str() != ROBOT_VIEW), "{widgets:?}");
}
