//! The Camera view over a camera made up in memory, through the command API. The pictures come from a decoder made up too,
//! which paints the number of each frame as a colour; no test opens a real camera.

use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_view_api::View as _;
use sw_api_types::{CursorId, SessionTime, TrackRef, WidgetSourceOwned};
use sw_camera::fixtures::{Camera, FRAME};
use sw_camera::{FramePicture, Pictures};
use sw_camera_api::CameraFrame;
use sw_camera_ui::CAMERA_VIEW;
use sw_panel_testkit::{Bench, Opened, shows, texts, until};
use wire_weaver::CallContext;
use ww_si::Nanos;

/// Frames of the camera of a test.
const FRAMES: i64 = 40;
/// The frames that camera lost, counted from 0.
const LOST: std::ops::Range<i64> = 12..20;
/// Levels of red from one frame's picture to the next one's.
const LEVELS: u64 = 6;

/// A decoder that paints the number of a frame.
struct Counter;

impl Pictures for Counter {
    fn picture(&self, _track: TrackRef, frame: &CameraFrame) -> Option<FramePicture> {
        let red = u8::try_from(frame.number.get() * LEVELS).expect("few frames");
        let size = [64, 48];
        FramePicture::new(size, [red, 40, 90, 255].repeat(size[0] * size[1]).into())
    }
}

/// A view on a camera without the frames [LOST].
struct Viewed {
    bench: Bench,
    h: Harness<'static, Opened>,
}

impl Viewed {
    /// The view, its pictures from a [Counter] with `decodes`.
    fn new(decodes: bool) -> Self {
        let bench = Bench::start();
        let track = Camera::of_frames(FRAMES).without(LOST).record(&bench.commands.captures(), 1);
        if decodes {
            bench.commands.camera_pictures().set(Arc::new(Counter));
        }
        let kind = sw_panels::widget_kind(CAMERA_VIEW).expect("the kind is linked");
        let h = bench.show((kind.spawn)(Some(&WidgetSourceOwned::Track(track))), vec2(360.0, 260.0));
        Self { bench, h }
    }

    /// The person puts the playhead to `ns`.
    fn put(&self, ns: i64) {
        let served = self.bench.commands.clone().served();
        let at = Some(SessionTime::new(Nanos::new(ns)));
        let moved = futures_lite::future::block_on(served.view().set_cursor(&CallContext::local(), CursorId::Playhead, at));
        moved.expect("the person moves it");
    }

    /// Draws until the view shows the picture of frame `number` of the recording.
    fn pictures(&mut self, number: i64) {
        let name = format!("Picture of frame {number}");
        until(&mut self.h, &name, |h| texts(h).iter().any(|text| *text == name));
    }

    /// Clicks the button `label` once it stands still: the text under a new picture may take another line and move it.
    fn click(&mut self, label: &str) {
        let before = std::cell::Cell::new(None);
        until(&mut self.h, label, |h| {
            let now = h.get_by_label(label).rect();
            before.replace(Some(now)) == Some(now)
        });
        self.h.get_by_label(label).click();
    }

    /// The number painted on the picture that shows, read from the pixels of the window.
    fn painted(&mut self, number: i64) -> i64 {
        let middle = self.h.get_by_label(&format!("Picture of frame {number}")).rect().center();
        let drawn = self.h.render().expect("rendered");
        let red = drawn.get_pixel(middle.x as u32, middle.y as u32).0[0];
        i64::try_from((u64::from(red) + LEVELS / 2) / LEVELS).expect("small")
    }

    /// Whether the button `label` can be used.
    fn is_on(&self, label: &str) -> bool {
        !self.h.get_by_label(label).accesskit_node().is_disabled()
    }

    /// Which frame the playhead stands at, counted from 0.
    fn head(&self) -> i64 {
        self.bench.commands.playhead().expect("it stands somewhere").raw() / FRAME.0
    }
}

/// The number in the recording of the frame counted `number` from 0 at the camera; `None` for one that is not there.
fn counted(number: i64) -> Option<i64> {
    let is_there = number < FRAMES && !LOST.contains(&number);
    is_there.then(|| number + 1 - if number >= LOST.end { LOST.end - LOST.start } else { 0 })
}

#[test]
fn the_picture_is_that_of_the_frame_at_the_playhead_at_a_hundred_places() {
    let mut view = Viewed::new(true);
    let next = |last: &u64| Some(last.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407));
    for drawn in std::iter::successors(Some(11_u64), next).skip(1).take(100) {
        let place = i64::try_from(drawn >> 20).expect("44 bits") % ((FRAMES + 2) * FRAME.0);
        view.put(place);
        match counted(place / FRAME.0) {
            Some(number) => {
                view.pictures(number);
                assert_eq!(view.painted(number), number, "at {place}");
                assert!(texts(&view.h).contains(&format!("Frame {number}")), "its number is told at {place}");
            }
            None => until(&mut view.h, "no frame", |h| shows(h, "No frame here") && !shows(h, "Picture of frame")),
        }
    }
}

#[test]
fn a_step_goes_both_ways_by_button_and_by_key() {
    let mut view = Viewed::new(true);
    view.put(10 * FRAME.0 + 5);
    view.pictures(11);
    view.click("Frame forward");
    view.pictures(12);
    assert_eq!(view.head(), 11, "the playhead goes with it");
    view.h.key_press(Key::Period);
    view.pictures(13);
    assert_eq!(view.head(), LOST.end, "over the frames lost");
    view.h.key_press(Key::Comma);
    view.pictures(12);
    view.click("Frame back");
    view.pictures(11);
    assert_eq!(view.head(), 10);
}

/// A person who clicks a button again and again hits it each time: over a gap, and as the first frame is read.
#[test]
fn the_buttons_stay_in_place_over_a_gap() {
    let mut view = Viewed::new(true);
    let forward = |view: &Viewed| view.h.get_by_label("Frame forward").rect();
    view.put(10 * FRAME.0 + 5);
    view.pictures(11);
    let place = forward(&view);
    view.h.step();
    assert_eq!(forward(&view), place, "right from the first picture");
    view.put(15 * FRAME.0);
    until(&mut view.h, "the gap", |h| shows(h, "No frame here"));
    for _frame in 0..3 {
        assert_eq!(forward(&view), place, "over a gap");
        view.h.step();
    }
    view.put(10 * FRAME.0 + 5);
    view.pictures(11);
    assert_eq!(forward(&view), place, "at a frame again");
}

#[test]
fn a_gap_says_so_and_is_left_at_both_ends() {
    let mut view = Viewed::new(true);
    view.put(15 * FRAME.0);
    until(&mut view.h, "the gap", |h| shows(h, "No frame here"));
    assert!(!view.is_on("Start of frame"), "there is no frame to go to");
    assert!(view.is_on("Frame back") && view.is_on("Frame forward"));
    view.click("Frame back");
    view.pictures(12);
    view.put(5);
    view.pictures(1);
    assert!(!view.is_on("Frame back"), "the first frame");
    view.put((FRAMES - 1) * FRAME.0 + 5);
    view.pictures(32);
    assert!(!view.is_on("Frame forward"), "the last frame");
    view.click("Start of frame");
    let start = (FRAMES - 1) * FRAME.0;
    let commands = view.bench.commands.clone();
    until(&mut view.h, "the start of the frame", |_| commands.playhead().is_some_and(|at| at.raw() == start));
}

#[test]
fn without_a_decoder_the_place_says_so_and_the_numbers_show() {
    let mut view = Viewed::new(false);
    until(&mut view.h, "no playhead", |h| shows(h, "The playhead is nowhere"));
    view.put(3 * FRAME.0);
    until(&mut view.h, "the frame", |h| texts(h).iter().any(|text| text == "Frame 4"));
    assert!(shows(&view.h, "does not decode the pictures"));
    assert!(shows(&view.h, "00:00:00.099"), "its time: {:?}", texts(&view.h));
    assert!(shows(&view.h, "is not measured"), "how exact the time is");
}

#[test]
fn the_view_looks_as_it_did() {
    let mut view = Viewed::new(true);
    view.put(0);
    view.pictures(1);
    view.h.run_steps(4);
    view.h.snapshot_options("camera_view", &sw_panel_testkit::snapshot_options());
}
