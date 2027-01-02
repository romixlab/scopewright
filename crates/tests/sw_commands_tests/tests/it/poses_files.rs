//! Joints bound to the tracks of an MCAP log, whose numbers carry a unit (FILE-31): degrees and turns are converted, volts refused.
#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use crate::data_files::put;
use crate::poses::{at, part};
use crate::session::{name, refused};
use crate::sound::path;
use crate::{Bench, WALL_ZERO};
use std::collections::BTreeMap;
use sw_api::Scopewright as _;
use sw_api_types::TimeRange;
use sw_mcap::container::{ChannelText, SchemaText, Writer};
use sw_poses::fixtures::{ARM, ARM_FILE};
use sw_poses_api::{
    JointBindingOwned, JointStateAt, JointValue, MoveKnown, MoveWantedOwned, PoseAmount, PoseErrorOwned, PoseUnit, Poses as _,
};
use sw_session_api::{FileOpened, Session as _, Sources as _, Spill, Tapes as _};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The messages of [log], one a second: the arm goes up for the first half and comes back in the second.
const MESSAGES: u64 = 9;

/// A log of a robot: each second from the start of the session on, its shoulder in degrees, the motor of its elbow in turns, and the
/// voltage of its supply.
fn log() -> Vec<u8> {
    let mut file = Vec::new();
    let mut writer = Writer::new(&mut file, "test").expect("a head");
    let units = [("unit.shoulder", "deg"), ("unit.motor", "turns"), ("unit.bus", "V")];
    let units: BTreeMap<String, String> = units.map(|(name, unit)| (name.to_owned(), unit.to_owned())).into();
    let any = SchemaText { name: "Any", encoding: "jsonschema", data: b"{}" };
    let schema = writer.schema(any).expect("a schema");
    let arm = ChannelText { schema, topic: "/arm", encoding: "json", metadata: &units };
    let channel = writer.channel(arm).expect("a channel");
    let zero = u64::try_from(WALL_ZERO.0).expect("after 1970");
    for second in 0..MESSAGES {
        let up = second.min(MESSAGES - 1 - second);
        let text = format!(r#"{{"shoulder":{}.5,"motor":{up}.25,"bus":24.5}}"#, up * 10);
        writer
            .message(channel, Nanos::new(zero + second * 1_000_000_000), text.as_bytes())
            .expect("a message");
    }
    writer.finish().expect("an end");
    file
}

/// The one joint that the line `line` of a pose set binds.
fn binding(line: &str) -> JointBindingOwned {
    let set = sw_poses::text::read(&format!("pose-set model=\"{ARM}\" {{\n  {line}\n}}\n")).expect("a pose set");
    set.joints.first().expect("one joint").clone()
}

/// A project on disk with [log] read into it, and the pose set `crane` of [ARM], which binds nothing.
async fn with_log() -> Bench {
    let bench = Bench::on_files();
    let (poses, person) = (bench.served.poses(), Bench::person());
    let file = bench.root.path().join("arm_log.mcap");
    std::fs::write(&file, log()).expect("written");
    let file = path(file.to_str().expect("text"));
    let reply = bench.served.session().tapes().open_file(&person, file, None, Spill::Ask).await;
    let FileOpened::Items(opened) = reply.expect("opened") else {
        panic!("a file of items")
    };
    bench.read(opened).await;
    put(&bench, &person, ARM, ARM_FILE).await;
    let robot = sw_api_types::DataPathOwned(MaxLen::new(ARM.to_owned()).expect("a short path"));
    poses.make(&person, name("crane"), robot).await.expect("made");
    bench
}

/// The list named a track of a file one way and the robot view took another alone.
#[tokio::test(start_paused = true)]
async fn a_track_of_a_log_has_one_name_in_the_list_and_in_the_robot_view() {
    let bench = with_log().await;
    let (poses, person) = (bench.served.poses(), Bench::person());
    let listed = bench.served.session().sources().list(&person).await.expect("listed").into_inner();
    let listed: Vec<_> = listed.into_iter().map(|source| source.source).collect();
    let shoulder = listed.iter().find(|source| source.path.as_str() == "arm.shoulder[arm_log.mcap]");
    let source = shoulder.unwrap_or_else(|| panic!("the shoulder is listed: {listed:?}")).clone();

    let wanted = MoveWantedOwned {
        joint: part("shoulder"),
        moved: TimeRange::new(at(0), at(9_000)).expect("in order"),
        still: None,
        by: PoseAmount { number: 40.0, unit: PoseUnit::Degree },
        known: MoveKnown::About,
        stood: PoseAmount { number: 0.0, unit: PoseUnit::Degree },
        counts_per_turn: None,
    };
    let found = poses.find(&person, name("crane"), wanted).await.expect("looked");
    let proposed = found.proposals.iter().map(|proposal| &proposal.binding.source);
    let told: Vec<_> = proposed.chain(found.others.iter().map(|other| &other.source)).collect();
    assert!(told.contains(&&source), "the shoulder moved: {told:?}");
    assert!(told.iter().all(|told| listed.contains(told)), "{told:?} of {listed:?}");

    let by_list = JointBindingOwned {
        source,
        ..binding(r#"joint shoulder track="arm_log/arm.shoulder" field="value""#)
    };
    poses.bind(&person, name("crane"), by_list).await.expect("bound");
    let moment = poses.pose(&person, name("crane"), Some(at(2_500))).await.expect("a pose");
    let state = &moment.joints[0].state;
    assert!(matches!(state, JointStateAt::Held { value: JointValue::Angle(_), .. }), "{state:?}");
}

#[tokio::test(start_paused = true)]
async fn joints_follow_the_tracks_of_a_log_by_their_units() {
    let bench = with_log().await;
    let (poses, person) = (bench.served.poses(), Bench::person());
    let volts = binding(r#"joint shoulder track="arm_log/arm.bus" field="value""#);
    let Some(PoseErrorOwned::BadBinding { why }) = refused(poses.bind(&person, name("crane"), volts).await) else {
        panic!("volts turn no joint")
    };
    assert_eq!(why.as_str(), "the track counts in V, and this joint turns and takes an angle");
    let angle = binding(r#"joint lift track="arm_log/arm.shoulder" field="value""#);
    let answer = refused(poses.bind(&person, name("crane"), angle).await);
    assert!(matches!(answer, Some(PoseErrorOwned::BadBinding { .. })), "degrees slide no joint: {answer:?}");

    for line in [
        r#"joint shoulder track="arm_log/arm.shoulder" field="value""#,
        r#"joint elbow track="arm_log/arm.motor" field="value" ratio=10.0"#,
    ] {
        poses.bind(&person, name("crane"), binding(line)).await.expect("bound");
    }
    let moment = poses.pose(&person, name("crane"), Some(at(2_500))).await.expect("a pose");
    let degrees = |nth: usize| match moment.joints[nth].state {
        JointStateAt::Held { value: JointValue::Angle(angle), .. } => angle.get().to_degrees(),
        other => panic!("{} has no angle: {other:?}", moment.joints[nth].joint.as_str()),
    };
    assert!((degrees(0) - 20.5).abs() < 1e-6, "the shoulder in degrees: {}", degrees(0));
    assert!((degrees(1) - 81.0).abs() < 1e-6, "2.25 turns of the motor through a gear of 10: {}", degrees(1));
}
