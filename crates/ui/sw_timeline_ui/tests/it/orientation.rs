//! A track of numbers as an orientation, from its lane's menu (TL-384): what the person chose is
//! theirs, kept with the project and taken back by one undo.

use crate::session::TestSession;
use crate::sound::person_at_held;
use crate::spectrogram::{choose_far, open_menu};
use crate::{harness_of, settle};
use egui_kittest::kittest::Queryable as _;
use eventfull_orientation::{TrackOrientationsOwned, path_of};
use std::num::{NonZeroU16, NonZeroU32};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{History as _, Session as _};
use sw_api_types::{TrackId, TrackRef};
use sw_capture::{SeriesTrack, Tick, TickSpan, TrackHints};
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;
use ww_si::Magnitude;
use ww_tape::Element;

/// Samples a second of the sensor.
const RATE: u32 = 100;
/// A second on the session's clock.
const SECOND_NS: i64 = 1_000_000_000;
/// How long the sensor turns.
const SECONDS: u32 = 4;
/// The button of a lane's menu.
const ORIENTATION: &str = "Orientation";
/// The entry that looks for what the numbers mean (TL-386).
const FIND: &str = "Find orientation from the data\u{2026}";

/// Writes `imu`: a sensor that turns once about its Z axis, as quaternions w, x, y, z from the first second on.
fn recorded(commands: &TestSession) -> TrackRef {
    let mut capture = commands.captures().begin(1).expect("a run");
    let shape = SeriesTrack {
        label: "imu",
        dimensions: &[],
        channels: NonZeroU16::new(4).expect("not 0"),
        element: Element::F32,
        rate: NonZeroU32::new(RATE).expect("not 0"),
        scale: Magnitude::ONE,
    };
    let (track, mut series) = capture.add_series(&shape, Tick(SECOND_NS), TrackHints::default()).expect("a track");
    let half = |k: u32| (std::f64::consts::PI * f64::from(k) / f64::from(RATE * SECONDS)).sin_cos();
    let samples: Vec<f32> = (0..RATE * SECONDS).map(half).flat_map(|(sin, cos)| [cos as f32, 0.0, 0.0, sin as f32]).collect();
    series.push_samples(&samples).expect("written");
    drop(series);
    let run = capture.id();
    capture.close().expect("closed");
    let captures = commands.captures();
    let span = TickSpan::new(Tick(SECOND_NS), Tick(SECOND_NS * (1 + i64::from(SECONDS)))).expect("in order");
    captures.show_over(run, &[track], (captures.clock().key(), span)).expect("shown");
    TrackRef { run, track }
}

/// What the project keeps of how `track` says an orientation, in words.
fn kept(commands: &TestSession, track: TrackId) -> Option<String> {
    let value = commands.captures().store().path_value(&path_of(track))?;
    let read = TrackOrientationsOwned::read(&value).expect("a convention of this version");
    Some(read.orientations[0].words())
}

#[test]
fn an_orientation_chosen_in_the_lanes_menu_is_the_persons_and_undone_by_one_step() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let imu = recorded(&commands);
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    assert_eq!(kept(&commands, imu.track), None, "nobody said it yet");
    assert_eq!(commands.next_steps(commands.focused()).undo, None, "nothing was changed yet");

    open_menu(&mut h, imu.track);
    choose_far(&mut h, ORIENTATION);
    assert_eq!(kept(&commands, imu.track).as_deref(), Some("wxyz, body to world, Z up"));
    assert!(commands.next_steps(commands.focused()).undo.is_some(), "the choice is the person's");
    assert!(h.query_by_label("The lane was not changed").is_none());

    let served = commands.clone().served();
    futures_lite::future::block_on(served.session().history().undo(&CallContext::local())).expect("taken back");
    h.run_steps(2);
    assert_eq!(kept(&commands, imu.track), None, "one step");
    futures_lite::future::block_on(served.session().history().redo(&CallContext::local())).expect("done again");
    assert!(kept(&commands, imu.track).is_some());
}

#[test]
fn the_lanes_menu_asks_the_large_view_to_look_at_the_data_and_keeps_nothing() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let imu = recorded(&commands);
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, imu.track);
    choose_far(&mut h, FIND);
    let project = commands.focused();
    assert!(sw_timeline_ui::wants_find(&h.ctx, project, imu.track), "the view is asked");
    assert!(!sw_timeline_ui::wants_find(&h.ctx, project, imu.track), "once");
    assert_eq!(kept(&commands, imu.track), None, "the person picks an answer first");
}
