//! `session.orientations` through the gate (TL-384, TL-385): what a track says is set, read, undone and taken away, and the model
//! that turns by it.

use crate::Bench;
use crate::data_files::put;
use crate::session::refused;
use core::num::{NonZeroU16, NonZeroU32};
use sw_api::Scopewright as _;
use sw_api_types::{DataPathOwned, LookupError, SessionTime, TrackId};
use sw_capture::{Capture, SeriesTrack, Tick, TrackHints};
use sw_session_api::{
    History as _, MountingAngle, MountingMotions, OrientationDirection, OrientationDoubt, OrientationFormOwned, OrientationMounting,
    OrientationNumberOwned, OrientationOwned, OrientationPartOwned, OrientationSearch, OrientationUp, Orientations as _, Session as _,
    SessionError, TrackOrientationInfoOwned,
};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::{Index, Nanos};
use ww_tape::{Element, Magnitude};

const MESH_PATH: &str = "files/models/case.stl";

/// Ends `capture` and shows its run: the lanes know no run that is closed and was never shown.
fn show(bench: &Bench, capture: Capture) {
    let run = capture.id();
    capture.close().expect("closed");
    bench.commands.captures().show(run).expect("the run shown");
}

/// Records a series of `channels` numbers without names.
fn record(bench: &Bench, channels: u16) -> TrackId {
    let captures = bench.commands.captures();
    let mut capture = captures.begin_file(1, captures.file_clock(1), None).expect("a run");
    let shape = SeriesTrack {
        label: "imu",
        dimensions: &[],
        channels: NonZeroU16::new(channels).expect("not 0"),
        element: Element::F64,
        rate: NonZeroU32::MIN,
        scale: Magnitude::ONE,
    };
    let (track, mut writer) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
    writer.push_samples(&vec![1.0_f64; usize::from(channels)]).expect("written");
    drop(writer);
    show(bench, capture);
    track
}

/// A quaternion whose w, x, y and z are these channels, of a sensor upside down.
fn quaternion([w, x, y, z]: [u32; 4]) -> OrientationOwned {
    let channel = |channel| OrientationNumberOwned {
        track: None,
        at: OrientationPartOwned::Channel(Index::new(channel)),
    };
    let angle = MountingAngle::bounded;
    OrientationOwned {
        form: OrientationFormOwned::Quaternion { w: channel(w), x: channel(x), y: channel(y), z: channel(z) },
        direction: OrientationDirection::WorldToBody,
        up: OrientationUp::MinusZ,
        mounting: Some(OrientationMounting { roll: angle(180.0), pitch: angle(0.0), yaw: angle(0.0) }),
        name: None,
        frame: None,
    }
}

async fn got(bench: &Bench, cx: &CallContext, track: TrackId) -> TrackOrientationInfoOwned {
    bench.served.session().orientations().get(cx, track).await.expect("the track is there")
}

fn file(path: &str) -> Option<DataPathOwned> {
    Some(DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path")))
}

#[tokio::test(start_paused = true)]
async fn an_agent_sets_what_a_track_says_and_each_change_is_one_undo() {
    let bench = Bench::new();
    let track = record(&bench, 4);
    let (agent, session) = (Bench::agent(), bench.served.session());
    let orientations = session.orientations();
    let none = got(&bench, &agent, track).await;
    assert_eq!((none.orientation, none.is_kept), (None, false));
    assert!(none.why.is_some_and(|why| why.as_str().contains("say no orientation")));

    orientations.set(&agent, track, quaternion([3, 0, 1, 2])).await.expect("set");
    let told = got(&bench, &agent, track).await;
    assert!(told.is_kept);
    assert!(told.words.as_str().starts_with("xyzw, world to body, Z down"), "{}", told.words.as_str());
    let orientation = told.orientation.expect("it says one");
    let wanted = quaternion([3, 0, 1, 2]);
    assert_eq!(
        (&orientation.form, orientation.direction, orientation.up),
        (&wanted.form, wanted.direction, wanted.up)
    );
    let roll = orientation.mounting.expect("the sensor is turned").roll.get();
    assert!((roll.abs() - 180.0).abs() < 1e-6, "{roll}");

    orientations.clear(&agent, track).await.expect("taken away");
    assert_eq!(got(&bench, &agent, track).await.orientation, None);
    session.history().undo(&agent).await.expect("one step");
    assert!(got(&bench, &agent, track).await.is_kept);
    session.history().undo(&agent).await.expect("one step");
    assert!(!got(&bench, &agent, track).await.is_kept);
    let nothing = SessionError::Lookup { lookup: LookupError::UnknownEntry };
    assert_eq!(refused(orientations.clear(&agent, track).await), Some(nothing));
}

#[tokio::test(start_paused = true)]
async fn an_orientation_of_numbers_that_are_not_there_changes_nothing() {
    let bench = Bench::new();
    let track = record(&bench, 4);
    let agent = Bench::agent();
    let session = bench.served.session();
    let orientations = session.orientations();
    let why = orientations
        .set(&agent, track, quaternion([0, 1, 2, 4]))
        .await
        .expect_err("there is no fifth channel");
    assert!(why.to_string().contains("channel"), "{why}");
    let mut field = quaternion([0, 1, 2, 3]);
    if let OrientationFormOwned::Quaternion { w, .. } = &mut field.form {
        w.at = OrientationPartOwned::Field(MaxLen::new("q.w".to_owned()).expect("short"));
    }
    let why = orientations.set(&agent, track, field).await.expect_err("samples have no fields");
    assert!(why.to_string().contains("q.w"), "{why}");
    assert!(!got(&bench, &agent, track).await.is_kept);
    let unknown = Some(SessionError::Lookup { lookup: LookupError::UnknownTrack });
    let other = TrackId(track.0 ^ 1);
    assert_eq!(refused(orientations.set(&agent, other, quaternion([0, 1, 2, 3])).await), unknown);
    assert_eq!(refused(orientations.get(&agent, other).await), unknown);
}

#[tokio::test(start_paused = true)]
async fn the_model_is_a_mesh_file_of_the_project_and_an_undo_takes_it_back() {
    let bench = Bench::new();
    let track = record(&bench, 4);
    let person = Bench::person();
    let session = bench.served.session();
    let orientations = session.orientations();
    let missing = orientations.set_model(&person, track, file(MESH_PATH)).await;
    assert_eq!(refused(missing), Some(SessionError::NotFound));
    put(&bench, &person, MESH_PATH, "solid case\nendsolid case\n").await;
    put(&bench, &person, "files/notes.md", "no mesh").await;
    for wrong in ["files/notes.md", "scripts/case.stl"] {
        assert!(orientations.set_model(&person, track, file(wrong)).await.is_err(), "{wrong}");
    }
    orientations.set_model(&person, track, file(MESH_PATH)).await.expect("set");
    assert_eq!(got(&bench, &person, track).await.model, file(MESH_PATH));
    session.history().undo(&person).await.expect("one step");
    assert_eq!(got(&bench, &person, track).await.model, None);
    orientations.set_model(&person, track, file(MESH_PATH)).await.expect("set again");
    orientations.set_model(&person, track, None).await.expect("the built-in body");
    assert_eq!(got(&bench, &person, track).await.model, None);
}

/// Samples a second of the made sensors.
const RATE: u32 = 50;
/// How long they are recorded, in seconds.
const SECONDS: u32 = 8;
/// What the sensors are looked for by: all that is recorded, and those of the same device.
const EVERYWHERE: OrientationSearch = OrientationSearch { range: None, accelerometer: None, gyroscope: None };

/// Records each track with its label, its numbers and the sample of each time in seconds, all of one device.
fn record_sensors(bench: &Bench, tracks: &[(&str, u16, &dyn Fn(f64) -> Vec<f64>)]) -> Vec<TrackId> {
    let captures = bench.commands.captures();
    let mut capture = captures.begin(1).expect("a run");
    let mut ids = Vec::new();
    for (label, channels, sample) in tracks {
        let shape = SeriesTrack {
            label,
            dimensions: &[("device", "imu")],
            channels: NonZeroU16::new(*channels).expect("not 0"),
            element: Element::F64,
            rate: NonZeroU32::new(RATE).expect("not 0"),
            scale: Magnitude::ONE,
        };
        let (track, mut writer) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
        let times = (0..RATE * SECONDS).map(|nth| f64::from(nth) / f64::from(RATE));
        writer.push_samples(&times.flat_map(sample).collect::<Vec<f64>>()).expect("written");
        ids.push(track);
    }
    show(bench, capture);
    ids
}

/// The turn of a sensor at `seconds` as w, x, y and z, tilted both ways and turned, and the up it measures in its own axes.
fn tumbling(seconds: f64) -> ([f64; 4], [f64; 3]) {
    let (roll, pitch, yaw) = ((0.9 * seconds).sin(), 0.8 * (0.7 * seconds + 1.0).sin(), 1.5 * (0.5 * seconds).sin());
    let ((sr, cr), (sp, cp), (sy, cy)) = ((roll / 2.0).sin_cos(), (pitch / 2.0).sin_cos(), (yaw / 2.0).sin_cos());
    // the roll first, then the pitch, then the yaw
    let (w, x, y, z) = (cp * cr, cp * sr, sp * cr, -sp * sr);
    let turn = [cy * w - sy * z, cy * x - sy * y, cy * y + sy * x, cy * z + sy * w];
    (turn, [-pitch.sin(), roll.sin() * pitch.cos(), roll.cos() * pitch.cos()])
}

#[tokio::test(start_paused = true)]
async fn the_data_says_what_the_numbers_mean_and_nothing_is_kept_by_itself() {
    let bench = Bench::new();
    // x, y, z and w, as no name says
    let turn = |at| {
        let ([w, x, y, z], _) = tumbling(at);
        vec![x, y, z, w]
    };
    let acceleration = |at| tumbling(at).1.map(|part| part * 9.81).to_vec();
    let tracks = record_sensors(&bench, &[("imu.turn", 4, &turn), ("imu.accel", 3, &acceleration)]);
    let (agent, session) = (Bench::agent(), bench.served.session());
    let orientations = session.orientations();
    let found = orientations.find(&agent, tracks[0], EVERYWHERE).await.expect("looked at");
    assert_eq!(found.doubt, None, "{}", found.words.as_str());
    assert_eq!((found.accelerometer, found.gyroscope), (Some(tracks[1]), None));
    let best = found.fits.first().expect("some");
    assert_eq!(best.words.as_str(), "xyzw, body to world, Z up");
    assert!(best.error.get() < 1.0, "{}", best.error.get());
    assert!(best.up_error.is_some());
    assert_eq!(best.turn_error, None, "there is no gyroscope");
    assert!(!got(&bench, &agent, tracks[0]).await.is_kept, "finding keeps nothing");

    orientations
        .set(&agent, tracks[0], best.orientation.clone())
        .await
        .expect("set takes an answer as it is");
    let told = got(&bench, &agent, tracks[0]).await;
    assert!(told.is_kept);
    assert!(told.words.as_str().starts_with("xyzw, body to world, Z up"), "{}", told.words.as_str());
}

#[tokio::test(start_paused = true)]
async fn a_sensor_never_tilted_or_without_an_accelerometer_decides_nothing() {
    let bench = Bench::new();
    let flat = |at: f64| {
        let (sin, cos) = (at.sin() / 2.0).sin_cos();
        vec![cos, 0.0, 0.0, sin]
    };
    let tracks = record_sensors(&bench, &[("imu.turn", 4, &flat), ("imu.accel", 3, &|_| vec![0.0, 0.0, 9.81])]);
    let (agent, session) = (Bench::agent(), bench.served.session());
    let orientations = session.orientations();
    let found = orientations.find(&agent, tracks[0], EVERYWHERE).await.expect("looked at");
    assert_eq!(found.doubt, Some(OrientationDoubt::NeverTilted));
    assert!(found.words.as_str().contains("ilt"), "it says what to do: {}", found.words.as_str());
    let wrong = OrientationSearch { accelerometer: Some(tracks[0]), ..EVERYWHERE };
    let why = orientations.find(&agent, tracks[0], wrong).await.expect_err("four numbers are no accelerometer");
    assert!(why.to_string().contains("accelerometer"), "{why}");

    let alone = Bench::new();
    let tracks = record_sensors(&alone, &[("imu.turn", 4, &|at| tumbling(at).0.to_vec())]);
    let found = alone.served.session().orientations().find(&agent, tracks[0], EVERYWHERE).await.expect("looked at");
    assert_eq!(found.doubt, Some(OrientationDoubt::NoAccelerometer));
}

#[tokio::test(start_paused = true)]
async fn three_motions_say_how_the_sensor_sits() {
    let bench = Bench::new();
    // the sensor is turned to the right by 90 degrees against its thing: level, the nose down by 45 degrees, turned left by 90
    let sample = |at: f64| {
        let (half, (sin, cos)) = (core::f64::consts::FRAC_1_SQRT_2, core::f64::consts::FRAC_PI_8.sin_cos());
        match at {
            at if at < 2.0 => vec![half, 0.0, 0.0, -half],
            at if at < 4.0 => vec![cos * half, -sin * half, sin * half, -cos * half],
            _ => vec![1.0, 0.0, 0.0, 0.0],
        }
    };
    let track = record_sensors(&bench, &[("imu.turn", 4, &sample)])[0];
    let (agent, session) = (Bench::agent(), bench.served.session());
    let orientations = session.orientations();
    let at = |seconds: i64| SessionTime::new(Nanos::new(seconds * 1_000_000_000));
    let motions = MountingMotions { level: at(1), forward: at(3), left: at(5) };
    assert!(
        orientations.find_mounting(&agent, track, motions).await.is_err(),
        "nobody said what the numbers mean"
    );
    let plain = OrientationOwned {
        direction: OrientationDirection::BodyToWorld,
        up: OrientationUp::PlusZ,
        mounting: None,
        ..quaternion([0, 1, 2, 3])
    };
    orientations.set(&agent, track, plain.clone()).await.expect("set");
    let found = orientations.find_mounting(&agent, track, motions).await.expect("three good motions");
    let mounting = found.right_angled.expect("it sits at right angles");
    let angles = [mounting.roll, mounting.pitch, mounting.yaw].map(|angle| angle.get());
    assert!(
        angles.iter().zip([0.0, 0.0, -90.0]).all(|(angle, wanted)| (angle - wanted).abs() < 0.01),
        "{angles:?}"
    );
    assert!(found.apart.get() < 0.01, "{}", found.apart.get());
    let held = MountingMotions { forward: motions.level, ..motions };
    let why = orientations.find_mounting(&agent, track, held).await.expect_err("it was not tilted");
    assert!(why.to_string().contains("nose down"), "{why}");

    // kept with the track, it does not change what the same motions say
    orientations
        .set(&agent, track, OrientationOwned { mounting: Some(mounting), ..plain })
        .await
        .expect("set");
    let again = orientations.find_mounting(&agent, track, motions).await.expect("the same motions");
    assert!((again.measured.yaw.get() + 90.0).abs() < 0.01, "{}", again.measured.yaw.get());
}
