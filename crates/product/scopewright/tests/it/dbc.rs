//! DBC files on logs in the app (CAN-6, CAN-8): from a log dropped on the window to a lane of a signal by the lane's menu; a DBC
//! file that comes with a log, by a drop or a dialog, and the bar's question; one dropped on a lane, and one dropped elsewhere.

use egui::Pos2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::{block_on, ready};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_capture_api::{Capture as _, TrackFilterOwned};
use sw_can_ui::{Picked, Picker};
use wire_weaver::CallContext;

use crate::keep::until;
use crate::open::{Answers, Dropped, over_lanes};
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};
use crate::ways_in::open_lane_menu;

/// The entry of a lane's menu.
const ENTRY: &str = "Signals of a DBC file\u{2026}";
/// What a lane says while a DBC file is over it.
const HINT: &str = "Name the signals of these frames";
/// The signal of [DBC].
const SPEED: &str = "Engine.Speed";
/// One bus of candump.
const LOG: &str = "\
(1797513900.000000) can0 100#A00F
(1797513900.010000) can0 100#B00F
(1797513900.020000) can0 100#C00F
";
/// The line of a second bus.
const BODY: &str = "(1797513900.030000) body 200#01\n";
const DBC: &str = "BO_ 256 Engine: 8 Ecu\n SG_ Speed : 0|16@1+ (0.25,0) [0|16000] \"rpm\" Dash\n";
/// How far apart the rows the search for a lane hovers are, in points: less than a lane is tall.
const ROW_STEP: f32 = 8.0;

type App = Harness<'static, Settled>;

/// What the person picks in the panel's dialog.
struct Hand(PathBuf);

impl Picker for Hand {
    fn pick(&self) -> Picked {
        Box::pin(ready(Ok(Some(self.0.clone()))))
    }
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let file = dir.join(name);
    std::fs::write(&file, text).expect("written");
    file
}

/// Drops `files` together at `pos`.
fn drop_all(h: &mut App, pos: Pos2, files: &[PathBuf]) {
    h.hover_at(pos);
    h.step();
    for file in files {
        h.input_mut().dropped_files.push(Arc::new(Dropped(file.clone())));
    }
    h.step();
}

fn says(h: &App, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// Clicks `label` once it is there and can be used.
fn click(h: &mut App, label: &str) {
    until(h, label, |h| h.query_by_label(label).is_some_and(|control| !control.accesskit_node().is_disabled()));
    h.get_by_label(label).scroll_to_me();
    h.run_steps(4);
    h.get_by_label(label).click();
    h.run_steps(4);
}

/// Whether a track of the session is named by `name`.
fn has_track(session: &TestSession, name: &str) -> bool {
    let filter = TrackFilterOwned { tape: None, source: None, name: None };
    let tracks = block_on(session.served().capture().tracks(&CallContext::local(), filter, None, 100)).expect("the tracks");
    tracks.tracks.iter().any(|track| track.name.as_str().contains(name))
}

/// The app with the log dropped on its timeline and read; a point over its lanes.
fn logged(session: &TestSession, dir: &Path) -> (App, Pos2) {
    let mut h = app_on(session.clone());
    let pos = over_lanes(&h);
    drop_all(&mut h, pos, &[write(dir, "drive.log", LOG)]);
    until(&mut h, "the log is read", |h| says(h, "Opened drive.log"));
    h.run_steps(4);
    (h, pos)
}

#[test]
fn the_menu_of_an_imported_lane_leads_to_a_lane_of_a_signal() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let (mut h, _) = logged(&session, dir.path());
    sw_can_ui::use_picker(&h.ctx, Arc::new(Hand(write(dir.path(), "engine.dbc", DBC))));
    open_lane_menu(&mut h, ENTRY);
    click(&mut h, ENTRY);
    until(&mut h, "the panel of the track", |h| says(h, "The state of the bus is not recorded"));
    click(&mut h, "Bring in a file\u{2026}");
    click(&mut h, SPEED);
    assert!(!has_track(&session, SPEED), "a tick alone puts nothing on the timeline");
    click(&mut h, "Show on the timeline");
    until(&mut h, "the lane of the signal", |_| has_track(&session, SPEED));
    // the panel of the signals stands before the timeline
    h.query_all_by_label("Timeline").last().expect("its tab").click();
    h.run_steps(4);
    // TL-320: its name is only `value`, so the line under it says whose, with the unit of the file
    let whose = format!("{SPEED} \u{b7} ");
    until(&mut h, "the head of the lane names the signal and its unit", |h| {
        h.query_all_by_label_contains(&whose).next().is_some()
    });
    assert!(!says(&h, "SignalQuantity"), "no head names a type");
}

#[test]
fn a_dbc_file_dropped_with_a_log_is_offered_for_it() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session);
    let files = [write(dir.path(), "engine.dbc", DBC), write(dir.path(), "drive.log", LOG)];
    let pos = over_lanes(&h);
    drop_all(&mut h, pos, &files);
    until(&mut h, "the question", |h| says(h, "Use engine.dbc on can0 of drive.log?"));
    assert!(h.query_by_label(SPEED).is_none(), "nothing is used before the person says so");
    click(&mut h, "Use it");
    until(&mut h, "the panel names the signals", |h| h.query_by_label(SPEED).is_some());
    assert!(!says(&h, "Use engine.dbc on"), "the question is answered");
}

#[test]
fn a_dbc_file_picked_with_a_log_of_two_buses_is_offered_for_each() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session);
    let files = vec![
        write(dir.path(), "drive.log", &format!("{LOG}{BODY}")),
        write(dir.path(), "engine.dbc", DBC),
    ];
    h.state_mut().app_mut().use_picker(Arc::new(Answers::several(files)));
    h.run_steps(2);
    click(&mut h, "Import a file");
    until(&mut h, "the question", |h| says(h, "Use engine.dbc on a bus of drive.log?"));
    click(&mut h, "can0");
    until(&mut h, "the panel names the signals", |h| h.query_by_label(SPEED).is_some());
    assert!(says(&h, "Use engine.dbc on body of drive.log?"), "the other bus is still open");
    click(&mut h, "Not now");
    until(&mut h, "the question is gone", |h| !says(h, "Use engine.dbc on"));
}

#[test]
fn a_dbc_file_picked_with_a_log_for_the_importer_of_logs_is_offered_for_it() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = app_on(TestSession::new("roman", [1; 16]));
    let files = vec![write(dir.path(), "drive.log", LOG), write(dir.path(), "engine.dbc", DBC)];
    h.state_mut().app_mut().use_picker(Arc::new(Answers::several(files)));
    h.run_steps(2);
    click(&mut h, "File");
    click(&mut h, "Import");
    click(&mut h, "CAN log\u{2026}");
    until(&mut h, "the question", |h| says(h, "Use engine.dbc on can0 of drive.log?"));
}

/// A table opens no log, so the DBC file has nothing to wait for.
#[test]
fn a_dbc_file_dropped_with_a_table_is_brought_in_at_once() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = app_on(TestSession::new("roman", [1; 16]));
    let files = [write(dir.path(), "engine.dbc", DBC), write(dir.path(), "sweep.csv", "a,b\n1,2\n")];
    let pos = over_lanes(&h);
    drop_all(&mut h, pos, &files);
    until(&mut h, "it is in the project", |h| says(h, "engine.dbc is in the project as files/can/engine.dbc"));
}

#[test]
fn a_dbc_file_dropped_on_a_lane_of_frames_opens_there() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let (mut h, near) = logged(&session, dir.path());
    let file = write(dir.path(), "engine.dbc", DBC);
    let mut over = None;
    let mut y = 0.0;
    while over.is_none() && y < h.ctx.content_rect().height() {
        let pos = egui::pos2(near.x, y);
        h.input_mut().hovered_files = vec![egui::HoveredFile { path: Some(file.clone()), mime: String::new() }];
        h.hover_at(pos);
        h.step();
        over = h.query_by_label(HINT).is_some().then_some(pos);
        y += ROW_STEP;
    }
    let pos = over.expect("the lane says what a drop does");
    h.input_mut().hovered_files.clear();
    h.input_mut().dropped_files.push(Arc::new(Dropped(file)));
    h.step();
    until(&mut h, "the panel of the track names the signals", |h| h.query_by_label(SPEED).is_some());
    assert!(says(&h, "The state of the bus is not recorded"), "it is the panel of the track at {pos:?}");
}

#[test]
fn a_dbc_file_dropped_elsewhere_is_brought_in_and_says_where_it_is_used() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = app_on(TestSession::new("roman", [1; 16]));
    let pos = over_lanes(&h);
    drop_all(&mut h, pos, &[write(dir.path(), "engine.dbc", DBC)]);
    until(&mut h, "it is in the project", |h| says(h, "engine.dbc is in the project as files/can/engine.dbc"));
    assert!(says(&h, "The menu of a lane of CAN frames puts its signals on the timeline"));

    drop_all(&mut h, pos, &[write(dir.path(), "engine.dbc", "BO_ 1 Other: 8 Ecu\n")]);
    until(&mut h, "nothing is replaced", |h| says(h, "engine.dbc was not brought in: another file is"));
}
