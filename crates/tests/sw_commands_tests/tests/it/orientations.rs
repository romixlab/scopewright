//! `session.orientations` through the gate (TL-384, TL-385): what a track says is set, read, undone and taken away, and the model
//! that turns by it.

use crate::Bench;
use crate::data_files::put;
use crate::session::refused;
use core::num::{NonZeroU16, NonZeroU32};
use sw_api::Scopewright as _;
use sw_api_types::{DataPathOwned, LookupError, TrackId};
use sw_capture::{SeriesTrack, Tick, TrackHints};
use sw_session_api::{
    History as _, MountingAngle, OrientationDirection, OrientationFormOwned, OrientationMounting, OrientationNumberOwned, OrientationOwned,
    OrientationPartOwned, OrientationUp, Orientations as _, Session as _, SessionError, TrackOrientationInfoOwned,
};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_tape::{Element, Magnitude};

const MESH_PATH: &str = "files/models/case.stl";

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
    capture.close().expect("closed");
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
