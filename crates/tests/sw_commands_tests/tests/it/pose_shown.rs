//! `poses.arrows`, `poses.colours` and `poses.trace` through the gate (FILE-37): the made-up arm with a force, a torque and a
//! temperature of known values, and the path of its hand, which has to lie on a circle.
#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use crate::Bench;
use crate::data_files::put;
use crate::poses::{at, part, record};
use crate::session::{name, refused};
use sw_api::Scopewright as _;
use sw_api_types::SessionSpan;
use sw_capture::Tick;
use sw_poses::fixtures::{ARM, ARM_FILE};
use sw_poses_api::{
    ArrowPlaceOwned, ArrowScale, ArrowShows, ArrowStateOwned, ArrowValue, ColourState, NoValue, PoseErrorOwned, PoseLength, PosePoint,
    Poses as _, TRACE_POINTS_MAX, TraceAtOwned,
};
use ww_api::prelude::MaxLen;
use ww_si::Count;

const MILLISECOND: i64 = 1_000_000;
const JOINTS: &str = r#"    joint shoulder track="arm/angle" unit=deg
    joint lift track="arm/height" unit=mm
    joint elbow track="arm/elbow" unit=deg
"#;
const SHOWN: &str = r#"    arrow force part=hand unit=N {
        x track="arm/fx"
        z track="arm/fz" sign=-1
    }
    arrow force joint=lift frame=world unit=kN {
        x track="arm/load"
    }
    arrow torque joint=elbow unit=Nm {
        axis track="arm/torque"
    }
    arrow-scale force=(mm)10 torque=(mm)50
    colour temperature low=20 high=80 unit="°C" {
        part upper track="arm/warm"
        part hand track="arm/cold"
        part foot track="arm/nothing"
    }
"#;

/// Puts the arm and the pose set `crane` with these lines into the project of `bench`.
async fn crane(bench: &Bench, lines: &[&str]) {
    put(bench, &Bench::person(), ARM, ARM_FILE).await;
    let text = format!("pose-set model=\"{ARM}\" {{\n{}}}\n", lines.concat());
    let text = MaxLen::new(text).expect("short");
    bench.served.poses().write(&Bench::agent(), name("crane"), text).await.expect("a pose set");
}

/// Records `tracks` of the arm, `rate` samples a second from `start` milliseconds on.
fn recorded(bench: &Bench, (nonce, start, rate): (u64, i64, u32), tracks: &[(&str, Vec<f64>)]) {
    let captures = bench.commands.captures();
    let clock = captures.file_clock(nonce);
    captures.place_file(clock, Tick(start * MILLISECOND)).expect("placed");
    record(bench, (nonce, clock), ("arm", rate), tracks);
}

/// The arm a quarter turn to the left and lifted by 100 mm, with 3 N ahead of its hand, 4 N below it, 2 kN at its lift and -2 Nm
/// about its elbow. Its hand is at 0, 1.5, 0.1.
async fn loaded(bench: &Bench) {
    let steady = |value: f64| vec![value; 5];
    let tracks = [
        ("angle", steady(90.0)),
        ("height", steady(100.0)),
        ("elbow", steady(0.0)),
        ("fx", steady(3.0)),
        ("fz", steady(4.0)),
        ("load", steady(0.002)),
        ("torque", steady(-2.0)),
        ("warm", vec![40.0, 45.0, 50.0, 55.0, 60.0]),
        ("cold", steady(-5.5)),
    ];
    recorded(bench, (1, 10_000, 1), &tracks);
    crane(bench, &[JOINTS, SHOWN]).await;
}

fn metres(of: PosePoint) -> [f64; 3] {
    [of.x.get(), of.y.get(), of.z.get()]
}

#[track_caller]
fn is_at(is: PosePoint, wanted: [f64; 3]) {
    let off: f64 = metres(is).iter().zip(wanted).map(|(is, wanted)| (is - wanted).abs()).sum();
    assert!(off < 1e-9, "{:?} is not {wanted:?}", metres(is));
}

async fn arrows(bench: &Bench, milliseconds: i64) -> Vec<ArrowStateOwned> {
    let told = bench.served.poses().arrows(&Bench::agent(), name("crane"), Some(at(milliseconds))).await;
    told.expect("arrows").arrows.iter().map(|arrow| arrow.state.clone()).collect()
}

/// The value of an arrow, its ends and its age in milliseconds.
#[track_caller]
fn held(state: &ArrowStateOwned) -> (f64, PosePoint, PosePoint, i64) {
    let ArrowStateOwned::Held { value, from, to, taken } = state else {
        panic!("no arrow: {state:?}")
    };
    let value = match value {
        ArrowValue::Force(force) => force.get(),
        ArrowValue::Torque(torque) => torque.get(),
        ArrowValue::Unknown(_) => panic!("neither a force nor a torque"),
    };
    (value, *from, *to, taken.age.get() / MILLISECOND)
}

#[tokio::test(start_paused = true)]
async fn an_arrow_is_as_long_as_its_force_and_points_where_it_does() {
    let bench = Bench::on_files();
    loaded(&bench).await;
    let arrows = arrows(&bench, 12_300).await;

    // 3 N along X of a hand that looks along Y of the world, and 4 N down: 10 mm for each
    let (value, from, to, age) = held(&arrows[0]);
    assert!((value - 5.0).abs() < 1e-9, "3 and 4 at a right angle are 5, not {value}");
    is_at(from, [0.0, 1.5, 0.1]);
    is_at(to, [0.0, 1.53, 0.06]);
    assert_eq!(age, 300);

    // a force in the world does not turn with the arm: 0.002 kN are 2 N
    let (value, from, to, _) = held(&arrows[1]);
    assert!((value - 2.0).abs() < 1e-9, "{value}");
    is_at(from, [0.0, 0.0, 0.1]);
    is_at(to, [0.02, 0.0, 0.1]);

    // a torque below 0 turns clockwise as seen from above: its line points down, 50 mm for each Nm
    let (value, from, to, _) = held(&arrows[2]);
    assert_eq!(value, -2.0);
    is_at(from, [0.0, 1.0, 0.1]);
    is_at(to, [0.0, 1.0, 0.0]);
}

#[tokio::test(start_paused = true)]
async fn a_force_with_a_missing_lane_is_no_force_of_0() {
    let bench = Bench::on_files();
    loaded(&bench).await;
    let before = arrows(&bench, 9_000).await;
    assert!(
        before.iter().all(|state| *state == ArrowStateOwned::NoValue { why: NoValue::BeforeFirst }),
        "{before:?}"
    );

    let bench = Bench::on_files();
    let tracks = [("fx", vec![3.0; 5]), ("angle", vec![0.0; 5])];
    recorded(&bench, (1, 10_000, 1), &tracks);
    let lines = [
        "joint shoulder track=\"arm/angle\" unit=deg\n",
        "arrow force part=hand unit=N { x track=\"arm/fx\"; y track=\"arm/fy\" }\n",
        "arrow force part=mast unit=N { x track=\"arm/fx\" }\n",
        "arrow force part=upper { x track=\"arm/fx\" }\n",
        "arrow force part=foot unit=N { x track=\"arm/fx\" }\n",
    ];
    crane(&bench, &lines).await;
    let arrows = arrows(&bench, 12_000).await;
    assert_eq!(arrows[0], ArrowStateOwned::NoValue { why: NoValue::NoTrack }, "one lane of two is missing");
    assert_eq!(arrows[1], ArrowStateOwned::NoPlace { joint: part("lift") }, "nobody knows where the mast is");
    assert_eq!(arrows[2], ArrowStateOwned::NoValue { why: NoValue::NoUnit }, "a unit is never guessed");
    assert_eq!(held(&arrows[3]).0, 3.0);
}

#[tokio::test(start_paused = true)]
async fn a_colour_tells_the_value_of_its_lane() {
    let bench = Bench::on_files();
    loaded(&bench).await;
    let told = bench
        .served
        .poses()
        .colours(&Bench::agent(), name("crane"), Some(at(12_250)))
        .await
        .expect("colours");
    let scale = told.scale.as_ref().expect("a quantity");
    assert_eq!((scale.name.as_str(), scale.low, scale.high, scale.unit.as_str()), ("temperature", 20.0, 80.0, "°C"));
    let state = |nth: usize| match told.parts[nth].state {
        ColourState::Held { value, taken } => Ok((value, taken.age.get() / MILLISECOND)),
        ColourState::NoValue { why } => Err(why),
        ColourState::Unknown(_) => panic!("of a later version"),
    };
    assert_eq!(state(0), Ok((50.0, 250)));
    assert_eq!(state(1), Ok((-5.5, 250)), "below the low end it stays as it is");
    assert_eq!(state(2), Err(NoValue::NoTrack));
}

async fn trace(bench: &Bench, milliseconds: i64) -> TraceAtOwned {
    let path = bench.served.poses().trace(&Bench::agent(), name("crane"), Some(at(milliseconds))).await;
    path.expect("a path")
}

/// Holds each point of `path` to the circle of the hand: the elbow stands at a right angle, so it is the root of 1.25 m from the
/// shoulder, 0.2 m up.
#[track_caller]
fn is_on_the_circle(path: &TraceAtOwned) {
    for step in path.points.iter() {
        let [x, y, z] = metres(step.point);
        assert!(
            (x.hypot(y) - 1.25_f64.sqrt()).abs() < 1e-9 && (z - 0.2).abs() < 1e-9,
            "{x}, {y}, {z} is off the circle"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn the_path_of_the_hand_lies_on_its_circle_and_is_thinned() {
    let bench = Bench::on_files();
    // the shoulder turns from -90 to 90 degrees in 6 s, told 1,000 times a second
    let turned = (0..6_000_u32).map(|sample| -90.0 + f64::from(sample) * 0.03).collect();
    let steady = |value: f64| vec![value; 6_000];
    recorded(&bench, (1, 10_000, 1_000), &[("angle", turned), ("height", steady(200.0)), ("elbow", steady(90.0))]);
    crane(&bench, &[JOINTS, "    trace part=hand\n"]).await;
    let path = trace(&bench, 15_999).await;
    assert_eq!(path.range.start, at(10_999), "5 s back where nobody says");
    assert_eq!((path.points.len(), path.found), (TRACE_POINTS_MAX, Count::new(5_001)));
    is_on_the_circle(&path);
    assert_eq!(path.points.iter().filter(|step| step.is_start).count(), 1, "in one piece");
    let last = path.points.last().expect("points");
    assert_eq!(last.at, at(15_999));
    // the shoulder is at 89.97 degrees, the hand 0.5 m to the left of the elbow
    let angle = 89.97_f64.to_radians();
    is_at(last.point, [angle.cos() - 0.5 * angle.sin(), angle.sin() + 0.5 * angle.cos(), 0.2]);
}

#[tokio::test(start_paused = true)]
async fn a_path_breaks_where_a_joint_has_no_value() {
    let bench = Bench::on_files();
    let turned = (0..12_u32).map(|sample| f64::from(sample) * 5.0).collect();
    recorded(&bench, (1, 10_000, 1), &[("angle", turned), ("height", vec![200.0; 12])]);
    // nobody tells the elbow between the two recordings
    recorded(&bench, (2, 10_000, 1), &[("elbow", vec![90.0; 4])]);
    recorded(&bench, (3, 17_000, 1), &[("elbow", vec![90.0; 5])]);
    crane(&bench, &[JOINTS, "    trace part=hand span=(s)11.5\n"]).await;
    let path = trace(&bench, 21_000).await;
    is_on_the_circle(&path);
    let starts: Vec<_> = path.points.iter().filter(|step| step.is_start).map(|step| step.at).collect();
    assert_eq!(starts, [at(10_000), at(17_000)]);
    assert!(
        !path.points.iter().any(|step| step.at > at(14_000) && step.at < at(17_000)),
        "nothing is made up in between"
    );
}

#[tokio::test(start_paused = true)]
async fn a_path_needs_each_joint_on_the_way_and_no_other() {
    let bench = Bench::on_files();
    recorded(&bench, (1, 10_000, 1), &[("angle", vec![0.0, 30.0, 60.0])]);
    let shoulder = "joint shoulder track=\"arm/angle\" unit=deg\n";
    crane(&bench, &[shoulder, "trace part=hand\n"]).await;
    let path = trace(&bench, 12_000).await;
    assert_eq!((path.points.len(), path.unbound), (0, part("lift")), "the first one from the root is told");

    let (poses, person) = (bench.served.poses(), Bench::person());
    let mut wanted = poses.get(&person, name("crane")).await.expect("there").trace.expect("a path");
    wanted.part = part("upper");
    wanted.point.x = PoseLength::bounded(2.0);
    poses.bind_trace(&person, name("crane"), Some(wanted)).await.expect("bound");
    let path = trace(&bench, 12_000).await;
    assert!(path.unbound.is_empty(), "the upper part needs the shoulder alone");
    is_at(path.points.last().expect("points").point, [1.0, 3.0_f64.sqrt(), 0.0]);
    poses.bind_trace(&person, name("crane"), None).await.expect("taken away");
    let gone = poses.trace(&person, name("crane"), Some(at(12_000))).await;
    assert_eq!(refused(gone), Some(PoseErrorOwned::NotBound));
}

#[tokio::test(start_paused = true)]
async fn an_agent_binds_what_is_shown_by_commands() {
    let bench = Bench::on_files();
    loaded(&bench).await;
    let (poses, agent) = (bench.served.poses(), Bench::agent());
    let set = poses.get(&agent, name("crane")).await.expect("there");
    let hand = ArrowPlaceOwned::Part(part("hand"));
    poses
        .unbind_arrow(&agent, name("crane"), hand.clone(), ArrowShows::Force)
        .await
        .expect("it was there");
    assert_eq!(arrows(&bench, 12_000).await.len(), 2);
    let again = poses.unbind_arrow(&agent, name("crane"), hand, ArrowShows::Force).await;
    assert_eq!(refused(again), Some(PoseErrorOwned::NotBound));
    poses.bind_arrow(&agent, name("crane"), set.arrows[0].clone()).await.expect("bound");
    let scale = ArrowScale {
        force: PoseLength::bounded(0.1),
        torque: PoseLength::bounded(0.05),
    };
    poses.scale_arrows(&agent, name("crane"), scale).await.expect("scaled");
    let (value, _, to, _) = held(&arrows(&bench, 12_000).await[2]);
    assert!((value - 5.0).abs() < 1e-9, "the value stays");
    is_at(to, [0.0, 1.8, -0.3]);
    let nothing = ArrowScale { force: PoseLength::bounded(0.0), ..scale };
    let nothing = poses.scale_arrows(&agent, name("crane"), nothing).await;
    assert!(matches!(refused(nothing), Some(PoseErrorOwned::BadBinding { .. })));
    poses.bind_colour(&agent, name("crane"), None).await.expect("taken away");
    let told = poses.colours(&agent, name("crane"), Some(at(12_000))).await.expect("none");
    assert_eq!((told.scale, told.parts.len()), (None, 0));
    let mut long = poses.get(&agent, name("crane")).await.expect("there").trace;
    assert_eq!(long, None);
    long = Some(sw_poses_api::TraceBindingOwned {
        part: part("hand"),
        point: PosePoint {
            x: PoseLength::bounded(0.0),
            y: PoseLength::bounded(0.0),
            z: PoseLength::bounded(0.0),
        },
        span: SessionSpan::new(0),
    });
    let long = poses.bind_trace(&agent, name("crane"), long).await;
    assert!(matches!(refused(long), Some(PoseErrorOwned::BadBinding { .. })), "a path of no time");
}
