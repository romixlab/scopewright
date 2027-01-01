//! A camera in the Record panel and in the bottom bar, headless through `egui_kittest`, over the real command API behind its gate
//! and a made-up camera. No test opens a real one.
//!
//! A test clicks with `click_accesskit`: a row may grow between the frames of a pointer's click.

use egui::accesskit::Role;
use egui::{Ui, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_camera_in::{FakeCamera, FakeInput, FakePace, FakeStep};
use std::sync::Arc;
use std::time::Duration;
use sw_api::sw_camera_api::CameraState;
use sw_camera_in::{Counted, Without};
use sw_camera_in_ui::{CameraParts, OpenCameras};
use sw_record_testkit::Bench;
use sw_record_ui::{RECORD, RecordPanel};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ww_si::Count;

const ID: &str = FakeCamera::WEBCAM_ID;
/// The button that opens and closes the camera, by the name a screen reader gives it: the sound card beside it has one too.
const PREVIEW: &str = "Preview Fake webcam";
/// The panel's size: every input in view.
const TALL: egui::Vec2 = vec2(700.0, 6000.0);
/// Most frames a test waits for an answer.
const STEPS_MAX: usize = 20_000;

/// The panel and the bottom bar's entry over it, as a window has both.
struct Window {
    panel: RecordPanel,
    open: OpenCameras,
}

impl Window {
    fn ui(&mut self, ui: &mut Ui) {
        if self.open.poll(ui.ctx()).is_some() {
            self.open.ui(ui);
        }
        self.panel.ui(ui);
    }
}

/// A session with one made-up camera, in a window.
struct Seen {
    input: FakeInput,
    pc: Arc<Counted>,
    bench: Bench,
    h: Harness<'static, Window>,
}

fn window(bench: &Bench) -> Harness<'static, Window> {
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let api = bench.api.clone().promises(runtime);
    let parts = CameraParts::new(api.clone(), bench.commands.clone());
    let window = Window {
        panel: RecordPanel::new(api.clone(), vec![Box::new(parts)]),
        open: OpenCameras::new(api, bench.commands.clone()),
    };
    let mut h = sw_ui_testkit::settled_with(TALL, (manual, bench.tasks.clone()), Window::ui, window);
    // the first frames were laid out without the theme: a click would miss
    h.run_steps(2);
    h
}

fn seen(camera: FakeCamera) -> Seen {
    let bench = Bench::new();
    let input = FakeInput::new([camera.paced(FakePace::Stepped)]);
    let pc = Arc::new(Counted::new(input.clone()));
    bench.commands.use_cameras_of(pc.clone());
    let h = window(&bench);
    let mut seen = Seen { input, pc, bench, h };
    seen.until("the camera is read", |h| h.query_by_label(PREVIEW).is_some());
    seen
}

impl Seen {
    /// Runs frames until `done` holds: the camera's thread runs beside them.
    fn until(&mut self, what: &str, done: impl Fn(&Harness<'_, Window>) -> bool) {
        until(&mut self.h, what, done);
    }

    fn click(&mut self, label: &str) {
        self.until(label, |h| h.query_by_label(label).is_some_and(|node| !node.accesskit_node().is_disabled()));
        self.h.get_by_label(label).click_accesskit();
        self.h.step();
    }

    /// Ticks the camera and clicks Record.
    fn records(&mut self) {
        // its device's heading has the same name
        self.h.get_by_role_and_label(Role::CheckBox, "Fake webcam").click_accesskit();
        self.click(RECORD);
        self.until("the bar names it", |h| h.query_by_label("Close Fake webcam").is_some());
    }

    fn opens(&self) -> u32 {
        self.pc.opens().get()
    }
}

fn until(h: &mut Harness<'_, Window>, what: &str, done: impl Fn(&Harness<'_, Window>) -> bool) {
    for _ in 0..STEPS_MAX {
        if done(h) {
            return;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("{what}: not within {STEPS_MAX} frames; the window shows {:#?}", h.root());
}

fn says(h: &Harness<'_, Window>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn preview_is_off_at_the_start_and_opens_and_closes_the_camera() {
    let mut seen = seen(FakeCamera::webcam());
    seen.h.run_steps(50);
    assert_eq!(seen.opens(), 0, "nothing opens a camera but a click");
    assert!(seen.h.query_by_label("Close Fake webcam").is_none(), "no camera is open");

    seen.click(PREVIEW);
    seen.until("the bar names it", |h| h.query_by_label("Close Fake webcam").is_some());
    seen.input.release(ID, 1);
    seen.until("the picture shows", |h| h.query_by_label("Preview of Fake webcam").is_some());
    seen.click(PREVIEW);
    seen.until("the bar lets it go", |h| h.query_by_label("Close Fake webcam").is_none());
    assert!(!seen.input.is_open(ID));
}

#[test]
fn the_bar_closes_an_open_camera() {
    let mut seen = seen(FakeCamera::webcam());
    seen.click(PREVIEW);
    seen.click("Close Fake webcam");
    seen.until("it is closed", |h| h.query_by_label("Close Fake webcam").is_none());
    assert!(!seen.input.is_open(ID));
}

#[test]
fn a_ticked_camera_records_and_tells_its_size_an_hour() {
    let mut seen = seen(FakeCamera::webcam());
    assert!(says(&seen.h, "size not measured"), "nothing is guessed before it was open");
    seen.records();
    seen.input.release(ID, 60);
    seen.until("the size is measured", |h| says(h, "an hour"));
    let open = seen.bench.commands.open_cameras();
    assert!(matches!(open.as_slice(), [(_, _, CameraState::Recording)]), "{open:?}");
}

#[test]
fn dim_light_is_told_with_both_rates() {
    let mut seen = seen(FakeCamera::webcam().with_step(20, FakeStep::Darken));
    seen.click(PREVIEW);
    seen.until("it is open", |h| h.query_by_label("Close Fake webcam").is_some());
    seen.input.release(ID, 80);
    seen.until("it says why", |h| says(h, "Too dark: 15 instead of 30 frames a second"));
}

#[test]
fn a_camera_in_use_is_off_and_says_who_has_it() {
    let seen = seen(FakeCamera::webcam().used_by(4_711, "firefox"));
    assert!(says(&seen.h, "firefox uses this camera. Close it there first."));
    assert!(seen.h.get_by_label(PREVIEW).accesskit_node().is_disabled());
    assert_eq!(seen.opens(), 0);
}

#[test]
fn lost_frames_are_counted_beside_the_camera() {
    let mut seen = seen(FakeCamera::webcam().with_step(3, FakeStep::Lose(Count::new(4))));
    seen.records();
    seen.input.release(ID, 6);
    seen.until("it says how many", |h| says(h, "4 frames were lost"));
}

#[test]
fn a_system_without_cameras_says_why() {
    let bench = Bench::new();
    bench.commands.use_cameras_of(Arc::new(Without("Not on this system.")));
    let mut h = window(&bench);
    until(&mut h, "the reason", |h| says(h, "Cameras are off: Not on this system."));
}

/// A screen reader tells the Preview of each input from the others by its name.
#[test]
fn each_preview_is_named_after_its_input() {
    let seen = seen(FakeCamera::webcam());
    let named = |node: egui_kittest::Node<'_>| node.accesskit_node().label().filter(|label| label.starts_with("Preview"));
    let names: Vec<String> = seen.h.query_all_by_role(Role::CheckBox).filter_map(named).collect();
    let apart: std::collections::BTreeSet<&String> = names.iter().collect();
    assert!(
        names.len() > 1 && names.iter().any(|name| name == PREVIEW),
        "the camera and the sound card: {names:?}"
    );
    assert_eq!(apart.len(), names.len(), "no two are called the same: {names:?}");
}

/// Nothing tells of a camera that is plugged in: the panel looks again by itself, also where it listens to all it shows.
#[test]
fn a_camera_that_is_plugged_in_later_is_listed() {
    let bench = Bench::with_cards(Vec::new());
    let input = FakeInput::new([FakeCamera::webcam().paced(FakePace::Stepped)]);
    input.unplug(ID);
    bench.commands.use_cameras_of(Arc::new(Counted::new(input.clone())));
    let mut h = window(&bench);
    until(&mut h, "the other inputs are read", |h| h.query_by_label(RECORD).is_some());
    h.run_steps(50);
    assert!(h.query_by_label(PREVIEW).is_none(), "no camera is there yet");

    input.plug(ID);
    until(&mut h, "the camera is listed", |h| h.query_by_label(PREVIEW).is_some());
}
