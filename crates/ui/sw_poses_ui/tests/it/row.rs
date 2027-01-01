//! The robot as a row of small pictures (FILE-36): the poses they were drawn with, and the lane in another window.

use crate::arm::{Viewed, record};
use crate::picking::{Lanes, written_in};
use crate::portrait::{NEAR, PATIENCE, REST, at, shoulder};
use egui_kittest::HarnessBuilder;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::time::Instant;
use sw_api::Scopewright as _;
use sw_api::sw_view_api::View as _;
use sw_api_types::{SessionTime, TimeRange};
use sw_export_ui::RenderState;
use sw_poses_ui::{PICTURES_MAX, RobotRow, RowViewer, Shot};
use wire_weaver::CallContext;

/// A row of the arm, and what a lane sees of it.
fn row(view: &Viewed) -> (RobotRow, RowViewer) {
    let (_builder, state): (HarnessBuilder<()>, RenderState) = eventfull_headless::gpu_harness();
    let made = RobotRow::new((&view.h.ctx, state), &view.bench.commands, ("crane", None));
    let row = made.expect("a thread starts");
    let viewer = row.viewer();
    (row, viewer)
}

/// Waits until `done` holds of what `viewer` sees.
fn wait(viewer: &RowViewer, what: &str, done: impl Fn(&RowViewer) -> bool) {
    let began = Instant::now();
    while !done(viewer) {
        assert_eq!(viewer.failed(), None);
        assert!(began.elapsed() < PATIENCE, "waited for {what}");
        std::thread::park_timeout(REST);
    }
}

/// The pictures of `all`, once each is there.
fn shots(viewer: &RowViewer, all: &[SessionTime]) -> Vec<Shot> {
    wait(viewer, "the pictures", |viewer| all.iter().all(|at| viewer.shot(*at).is_some()));
    all.iter().map(|at| viewer.shot(*at).expect("it is there")).collect()
}

#[test]
fn a_row_over_a_move_changes_from_left_to_right() {
    let view = Viewed::bound();
    let (_row, viewer) = row(&view);
    let seconds = [12_000, 13_000, 14_000, 16_000];
    // the device at the tip tells its last values at 16 s
    let moments = seconds.map(at);
    viewer.want(moments.to_vec(), &view.h.ctx);
    let shots = shots(&viewer, &moments);
    for (shot, milliseconds) in shots.iter().zip(seconds) {
        assert_eq!(shot.told.at, at(milliseconds), "each has the pose of its own time");
        // 10 degrees more each second from 10 s on
        let wanted = f64::from(i32::try_from((milliseconds - 10_000) / 1_000).expect("small") * 10).to_radians();
        let angle = shoulder(&shot.told).expect("it has a value");
        assert!((angle - wanted).abs() < NEAR, "at {milliseconds}: {angle}, not {wanted}");
    }
    let pictures: Vec<_> = shots.iter().map(|shot| shot.picture.as_ref().expect("each joint has a value")).collect();
    for pair in pictures.windows(2) {
        let [left, right] = pair else { panic!("two of them") };
        assert_eq!(left.resolution(), right.resolution());
        let differ = left.pixels().iter().zip(right.pixels()).filter(|(left, right)| left != right).count();
        assert!(differ > left.pixels().len() / 200, "the arm moved: {differ} pixels differ");
    }
}

#[test]
fn a_moment_where_a_joint_has_no_value_has_no_picture() {
    let view = Viewed::bound();
    let (_row, viewer) = row(&view);
    // the device at the tip tells its first values at 11.5 s
    let moments = [at(11_000), at(12_000)];
    viewer.want(moments.to_vec(), &view.h.ctx);
    let [before, after] = shots(&viewer, &moments).try_into().expect("two");
    assert!(before.picture.is_none(), "nobody knows where the lift is");
    assert!(
        before.joints.iter().any(|(joint, value)| joint == "lift" && value.starts_with("no value")),
        "{:?}",
        before.joints
    );
    assert!(after.picture.is_some());
}

#[test]
fn a_change_of_the_tracks_reads_the_poses_again() {
    let view = Viewed::bound();
    let (row, viewer) = row(&view);
    viewer.want(vec![at(12_000)], &view.h.ctx);
    let [first] = shots(&viewer, &[at(12_000)]).try_into().expect("one");
    assert_eq!(shoulder(&first.told).map(f64::to_degrees).map(f64::round), Some(20.0));

    // the base recorded once more over the same time, and it stood elsewhere
    let captures = view.bench.commands.captures();
    let clock = captures.file_clock(3);
    captures.place_file(clock, sw_capture::Tick(11_000_000_000)).expect("placed");
    record(&view.bench, (3, clock), ("base", 1), &[("angle", vec![70.0; 10])]);
    row.tracks_changed();
    let is_new = |viewer: &RowViewer| {
        let shot = viewer.shot(at(12_000)).expect("the old one stays until then");
        shoulder(&shot.told).map(f64::to_degrees).map(f64::round) == Some(70.0)
    };
    wait(&viewer, "the new pose", is_new);
}

#[test]
fn a_row_keeps_no_more_pictures_than_its_limit() {
    let view = Viewed::bound();
    let (_row, viewer) = row(&view);
    // no joint has a value then, so that nothing waits for the GPU
    let most = i64::from(PICTURES_MAX.get());
    let all: Vec<SessionTime> = (0..most + 20).map(at).collect();
    viewer.want(all.clone(), &view.h.ctx);
    wait(&viewer, "as many as are kept", |viewer| viewer.kept() == PICTURES_MAX);
    // a lane elsewhere: the old ones make room
    let later: Vec<SessionTime> = (most..most + 20).map(at).collect();
    viewer.want(later.clone(), &view.h.ctx);
    shots(&viewer, &later);
    assert_eq!(viewer.kept(), PICTURES_MAX);
}

/// How many pictures of robots the window of `lanes` holds on its GPU.
fn textures(lanes: &Lanes) -> usize {
    let textures = lanes.ctx.tex_manager();
    let textures = textures.read();
    textures.allocated().filter(|(_, meta)| meta.name == "robot.row").count()
}

/// Draws both windows until `done` holds of the timeline and what it painted.
fn until(view: &mut Viewed, lanes: &mut Lanes, (what, done): (&str, impl Fn(&Lanes, usize) -> bool)) {
    let began = Instant::now();
    loop {
        view.h.step();
        let shapes = lanes.draw(Vec::new());
        let no_pose = written_in(&shapes, "no pose");
        if done(lanes, no_pose) {
            return;
        }
        let pictures = textures(lanes);
        assert!(
            began.elapsed() < PATIENCE,
            "waited for {what}: {pictures} pictures, {no_pose} places without a pose"
        );
        std::thread::park_timeout(REST);
    }
}

#[test]
fn the_button_puts_the_row_on_the_timeline_of_another_window_and_takes_it_away() {
    let mut view = Viewed::bound();
    let mut lanes = Lanes::beside(&view.h, &view.bench);
    assert_eq!(textures(&lanes), 0);
    // the recording begins at 10 s, and the device at the tip at 11.5 s; a timeline opens at 0
    let range = TimeRange::new(at(10_500), at(16_500)).expect("in order");
    let served = view.bench.commands.clone().served();
    block_on(served.view().show(&CallContext::local(), range, None)).expect("the person goes there");
    view.click("Row");
    until(
        &mut view,
        &mut lanes,
        ("pictures and a place without a pose", |lanes, no_pose| textures(lanes) >= 3 && no_pose >= 1),
    );
    view.click("Row");
    until(&mut view, &mut lanes, ("the lane is gone", |lanes, no_pose| textures(lanes) == 0 && no_pose == 0));
    assert!(view.h.query_by_label("Row").is_some());
}
