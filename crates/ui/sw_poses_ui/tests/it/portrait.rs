//! The robot drawn on no screen (FILE-36): each frame of a film has the pose of its own time, by the angle it was drawn with, and
//! the lane below it stands at the same time.

use crate::arm::{MILLISECOND, Viewed, name};
use egui::vec2;
use egui_kittest::kittest::Queryable as _;
use eventfull_export_picture::{Offscreen, PictureSize};
use std::time::{Duration, Instant};
use sw_api::sw_picture_api::video::SceneOwned;
use sw_api_types::{SessionTime, TimeRange, TrackId};
use sw_export_ui::{DrawsPicture as _, PictureOf, RenderState};
use sw_panel_testkit::{shows, until};
use sw_poses_api::{JointStateAt, JointValue, PoseMomentOwned};
use sw_poses_ui::RobotPortrait;
use sw_ui_testkit::GpuRest;
use ve_theme::Tokens;
use ww_si::Nanos;

/// Long enough for a busy machine to read a pose; a test that waits for longer hangs.
pub(crate) const PATIENCE: Duration = Duration::from_secs(60);
/// How long a pass that has nothing yet rests.
pub(crate) const REST: Duration = Duration::from_millis(1);
/// How far an angle may be off its number, in radians.
pub(crate) const NEAR: f64 = 1e-9;

pub(crate) fn at(milliseconds: i64) -> SessionTime {
    SessionTime::new(Nanos::new(milliseconds * MILLISECOND))
}

/// What a film of the arm is drawn on.
struct Stage {
    view: Viewed,
    _gpu: GpuRest,
    offscreen: Offscreen,
    began: Instant,
}

impl Stage {
    fn new() -> Self {
        let view = Viewed::bound();
        let (_builder, state): (egui_kittest::HarnessBuilder<()>, RenderState) = eventfull_headless::gpu_harness();
        let size = PictureSize::new(vec2(480.0, 360.0), 1.0).expect("a size the GPU draws");
        let offscreen = Offscreen::new(&view.h.ctx, &state, size, None, String::new()).expect("a picture");
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            Tokens::of(&view.h.ctx, theme).apply(offscreen.context(), theme);
        }
        Self { view, _gpu: GpuRest::of(state), offscreen, began: Instant::now() }
    }

    /// The lane of the track that moves the shoulder.
    fn lane(&self) -> TrackId {
        let commands = &self.view.bench.commands;
        let captures = commands.captures();
        let of_shoulder = |track: &TrackId| {
            let runs = captures.store().all_layers();
            let run = runs[track].first().expect("a run").run;
            let described = captures.store().described(run).expect("it is described");
            let id = sw_capture::eventfull_store::describe::track_def_id;
            described.tracks.values().any(|def| id(def) == *track && def.label == "angle")
        };
        captures.store().all_layers().into_keys().find(of_shoulder).expect("the base recorded its angle")
    }

    /// Lays out the next frame of `robot`, over as many passes as its reads take.
    fn frame(&mut self, robot: &mut RobotPortrait) {
        loop {
            let now = self.began.elapsed();
            let painted = self.offscreen.layout(now, &mut |ui, state| robot.draw(ui, state)).expect("it gets ready");
            assert_eq!(robot.failed(), None);
            if painted.is_some() {
                self.offscreen.next_frame();
                return;
            }
            std::thread::park_timeout(REST);
        }
    }
}

/// The angle of the shoulder in `told`, in radians.
pub(crate) fn shoulder(told: &PoseMomentOwned) -> Option<f64> {
    let joint = told.joints.iter().find(|joint| joint.joint.as_str() == "shoulder").expect("it is bound");
    match joint.state {
        JointStateAt::Held { value: JointValue::Angle(angle), .. } => Some(angle.get()),
        _ => None,
    }
}

#[test]
fn each_frame_of_a_film_is_drawn_with_the_angle_of_its_time() {
    let mut stage = Stage::new();
    let lane = stage.lane();
    // the window stands elsewhere: a film takes nothing from it
    stage.view.put(17_000);
    let span = TimeRange { start: at(10_000), end: at(15_000) };
    let scene = SceneOwned::Robot {
        set: name(),
        beside: Some(lane),
        span,
        follows: None,
        width: 480,
        height: 360,
    };
    let made = RobotPortrait::of_scene(&stage.view.h.ctx, &stage.view.bench.commands, &scene);
    let mut film = made.expect("a robot").expect("its lane is there");
    let began = Instant::now();
    while !film.read_on().expect("it reads") {
        assert!(began.elapsed() < PATIENCE, "the robot is not read");
        std::thread::park_timeout(REST);
    }
    let of = film.of();
    film.begin(of).expect("it begins");
    // forwards in steps that hit no sample, and once back
    for milliseconds in [10_000, 10_400, 11_000, 12_300, 12_999, 13_000, 14_700, 11_500] {
        film.go_to(at(milliseconds)).expect("the lane takes it");
        stage.frame(&mut film);
        let told = film.drawn().expect("a pose");
        assert_eq!(told.at, at(milliseconds), "the pose of the frame's own time");
        assert_eq!(film.lane_at(), Some(at(milliseconds)), "and the lane stands there too");
        // 10 degrees more each second from 10 s on, held until the next
        let wanted = f64::from(i32::try_from((milliseconds - 10_000) / 1_000).expect("small") * 10).to_radians();
        let angle = shoulder(told).expect("it has a value");
        assert!((angle - wanted).abs() < NEAR, "at {milliseconds}: {angle}, not {wanted}");
    }
}

#[test]
fn a_picture_tells_each_joint_as_it_was_drawn() {
    let mut stage = Stage::new();
    let commands = stage.view.bench.commands.clone();
    let mut robot = RobotPortrait::new(&stage.view.h.ctx, &commands, ("crane", Some(at(11_000))));
    let of = robot.of();
    robot.begin(of).expect("it begins");
    stage.frame(&mut robot);
    let (joints, room) = robot.joints().expect("it was drawn");
    assert_eq!(room.size(), vec2(480.0, 360.0), "it has all of the picture");
    let of = |name: &str| joints.iter().find(|(joint, _)| joint == name).map(|(_, value)| value.as_str());
    assert_eq!(of("shoulder"), Some("10.0°"));
    assert!(of("lift").is_some_and(|value| value.starts_with("no value")), "{joints:?}");

    // the same as its file has it: no time, so no pose is read
    let mut still = RobotPortrait::new(&stage.view.h.ctx, &commands, ("crane", None));
    still.begin(PictureOf { at: None, ..still.of() }).expect("it begins");
    stage.frame(&mut still);
    assert_eq!(still.drawn(), None);
}

#[test]
fn a_pose_set_that_is_not_there_says_so() {
    let stage = Stage::new();
    let mut robot = RobotPortrait::new(&stage.view.h.ctx, &stage.view.bench.commands, ("nobody", Some(at(11_000))));
    let began = Instant::now();
    let why = loop {
        match robot.read_on() {
            Err(why) => break why,
            Ok(is_read) => assert!(!is_read, "there is nothing to read"),
        }
        assert!(began.elapsed() < PATIENCE, "it neither reads nor fails");
        std::thread::park_timeout(REST);
    };
    assert_eq!(robot.failed(), Some(why));
}

#[test]
fn the_view_offers_its_export() {
    let mut view = Viewed::bound();
    view.put(13_000);
    view.says(&["30.0°"]);
    view.click("Export…");
    view.h.run_steps(4);
    until(&mut view.h, "the kinds of files", |h| h.query_all_by_label("Video").count() > 0);
    view.h.query_all_by_label("Video").next().expect("it is there").click();
    until(&mut view.h, "a lane can be below the robot", |h| shows(h, "Lane below"));
}
