//! Parts of the robot and the lanes that move them, lit and selected from both sides: the robot in one OS window, the timeline in
//! another.

use crate::arm::Viewed;
use egui::epaint::ClippedShape;
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Shape, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::time::Duration;
use sw_across::{Across, Joined};
use sw_api::Scopewright as _;
use sw_api::sw_view_api::View as _;
use sw_api_types::{SessionId, TrackId};
use sw_panel_testkit::{Bench, texts};
use sw_timeline_ui::TimelinePanel;
use sw_ui_testkit::Calls;
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ve_widget::Widget as _;
use ve_widget::context::Context;
use wire_weaver::CallContext;

/// The size of the window of the timeline, in points.
const LANES: egui::Vec2 = vec2(900.0, 500.0);
/// How far apart the points are at which the robot is tried for a part, in points.
pub(crate) const STEP: f32 = 12.0;
/// The room of the robot in its window: left of the list, under the head and over the foot.
pub(crate) const ROBOT: Rect = Rect { min: pos2(10.0, 60.0), max: pos2(510.0, 440.0) };
/// Most frames of a wait.
const FRAMES_MAX: usize = 1_000;

/// An OS window with the timeline of the project alone.
pub(crate) struct Lanes {
    pub(crate) ctx: egui::Context,
    cx: Context,
    panel: TimelinePanel,
    calls: Calls,
    project: SessionId,
    _joined: Joined,
}

impl Lanes {
    /// The timeline of `bench` in a window that shares with the one of `h`, drawn until its lanes stand.
    pub(crate) fn beside<S>(h: &Harness<'_, S>, bench: &Bench) -> Self {
        let ctx = egui::Context::default();
        ve_theme::setup(&ctx);
        let joined = Across::of(&h.ctx).join(&ctx);
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        let cx = sw_panels::context(bench.commands.clone(), runtime, (ctx.clone(), None));
        let mut panel = TimelinePanel::default();
        panel.init(&cx);
        let project = bench.commands.focused();
        let mut lanes = Self {
            ctx,
            cx,
            panel,
            calls: Calls::new(manual),
            project,
            _joined: joined,
        };
        for _frame in 0..FRAMES_MAX {
            lanes.draw(Vec::new());
            if lanes.panel.settled() {
                lanes.rest();
                return lanes;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the timeline did not settle: {:?}", lanes.panel.error());
    }

    /// Draws a frame in which `events` came; what it painted.
    pub(crate) fn draw(&mut self, events: Vec<Event>) -> Vec<ClippedShape> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, LANES)),
            events,
            ..egui::RawInput::default()
        };
        let (panel, cx, calls) = (&mut self.panel, &self.cx, &mut self.calls);
        let mut out = self.ctx.run_ui(input, |ui| {
            calls.frame(ui.ctx());
            panel.logic(cx);
            ui.set_min_size(ui.available_size());
            panel.ui(ui, cx, egui::Id::unique("lanes"));
        });
        out.textures_delta.clear();
        out.shapes
    }

    /// Lets the timeline tell the shared view where it stands.
    fn rest(&mut self) {
        for _frame in 0..60 {
            self.draw(Vec::new());
        }
    }

    /// The middle of the lane of `track`.
    fn at(&self, track: TrackId) -> Pos2 {
        self.panel.lane_rect(track).expect("the lane is on screen").center()
    }

    fn hover(&mut self, at: Pos2) {
        self.draw(vec![Event::PointerMoved(at)]);
        self.draw(Vec::new());
    }

    fn click(&mut self, at: Pos2) {
        self.hover(at);
        for pressed in [true, false] {
            let modifiers = Modifiers::NONE;
            self.draw(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers }]);
        }
    }

    /// The tracks whose lanes the timeline outlines.
    fn lit(&self) -> Vec<TrackId> {
        sw_timeline_ui::lit_lanes(&self.ctx, self.project).map(|lit| lit.to_vec()).unwrap_or_default()
    }
}

/// The track of the item at `path` of the device `role`.
fn track(view: &Viewed, role: &str, path: &str) -> TrackId {
    view.bench.commands.recorded_from(role, path).expect("it was recorded").0
}

/// The tracks selected in the project.
fn selected(view: &Viewed) -> Vec<TrackId> {
    let served = view.bench.commands.clone().served();
    let state = block_on(served.view().get(&CallContext::local())).expect("readable");
    state.selection.tracks.iter().map(|track| track.track).collect()
}

/// How often the last frame of the robot's window wrote `text` alone: a joint stands in the list, and at its part while it is lit.
pub(crate) fn written(view: &Viewed, text: &str) -> usize {
    written_in(&view.h.output().shapes, text)
}

/// The same among `shapes`.
pub(crate) fn written_in(shapes: &[ClippedShape], text: &str) -> usize {
    fn within(shape: &Shape, text: &str) -> usize {
        match shape {
            Shape::Vec(shapes) => shapes.iter().map(|shape| within(shape, text)).sum(),
            Shape::Text(own) => usize::from(own.galley.text() == text),
            _ => 0,
        }
    }
    shapes.iter().map(|clipped| within(&clipped.shape, text)).sum()
}

/// Draws both windows until `done` holds.
fn until(view: &mut Viewed, lanes: &mut Lanes, what: &str, done: impl Fn(&Viewed, &Lanes) -> bool) {
    for _frame in 0..FRAMES_MAX {
        view.h.step();
        lanes.draw(Vec::new());
        if done(view, lanes) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("waited for {what}; the window shows:\n{}", texts(&view.h).join("\n"));
}

/// Moves the pointer over the robot until the lane of `track` lights up: where a part is that it moves.
fn part_of(view: &mut Viewed, lanes: &Lanes, track: TrackId) -> Pos2 {
    let mut at = ROBOT.min;
    while at.y < ROBOT.max.y {
        view.h.hover_at(at);
        view.h.run_steps(2);
        if lanes.lit() == [track] {
            return at;
        }
        at.x += STEP;
        if at.x >= ROBOT.max.x {
            at = pos2(ROBOT.min.x, at.y + STEP);
        }
    }
    panic!("no part of the robot lights the lane");
}

/// The arm in its pose at 13 s, and the timeline beside it.
fn both() -> (Viewed, Lanes) {
    let mut view = Viewed::bound();
    view.put(13_000);
    view.says(&["300.0 mm"]);
    let lanes = Lanes::beside(&view.h, &view.bench);
    (view, lanes)
}

#[test]
fn a_part_under_the_pointer_lights_its_lane_in_the_other_window() {
    let (mut view, lanes) = both();
    let height = track(&view, "tip", "height");
    part_of(&mut view, &lanes, height);
    view.h.run_steps(2);
    assert_eq!(written(&view, "lift"), 2, "its row, and its name at the part");
    view.h.hover_at(pos2(1.0, 1.0));
    view.h.run_steps(2);
    assert!(lanes.lit().is_empty(), "the pointer went");
}

#[test]
fn a_row_under_the_pointer_lights_the_lane_and_a_follower_the_lane_of_its_leader() {
    let (mut view, lanes) = both();
    for (joint, role, path) in [("shoulder", "base", "angle"), ("grip", "tip", "motor")] {
        view.h.get_by_label(joint).hover();
        view.h.run_steps(3);
        assert_eq!(lanes.lit(), [track(&view, role, path)], "{joint}");
    }
}

#[test]
fn a_lane_under_the_pointer_lights_its_part_in_the_other_window() {
    let (mut view, mut lanes) = both();
    assert_eq!(written(&view, "lift"), 1, "the row alone");
    let at = lanes.at(track(&view, "tip", "height"));
    lanes.hover(at);
    view.h.run_steps(3);
    assert_eq!(written(&view, "lift"), 2, "its name stands at the part");
    lanes.hover(pos2(LANES.x - 1.0, LANES.y - 1.0));
    view.h.run_steps(3);
    assert_eq!(written(&view, "lift"), 1);
}

#[test]
fn a_click_on_a_part_selects_its_lane_and_another_lets_go() {
    let (mut view, mut lanes) = both();
    let height = track(&view, "tip", "height");
    let at = part_of(&mut view, &lanes, height);
    let click = |view: &mut Viewed| {
        for pressed in [true, false] {
            let modifiers = Modifiers::NONE;
            view.h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers });
            view.h.step();
        }
    };
    click(&mut view);
    until(&mut view, &mut lanes, "the lane is selected", |view, _| {
        selected(view) == [height] && texts(&view.h).iter().any(|text| text == "selected")
    });
    // past the time in which a second click makes a double click
    view.h.run_steps(20);
    click(&mut view);
    until(&mut view, &mut lanes, "nothing is selected", |view, _| {
        selected(view).is_empty() && !texts(&view.h).iter().any(|text| text == "selected")
    });
}

#[test]
fn a_click_on_a_lane_selects_its_part_in_the_other_window() {
    let (mut view, mut lanes) = both();
    let height = track(&view, "tip", "height");
    let at = lanes.at(height);
    lanes.click(at);
    until(&mut view, &mut lanes, "the joint is selected", |view, _| {
        selected(view) == [height] && written(view, "lift (selected)") == 1
    });
    assert_eq!(texts(&view.h).iter().filter(|text| *text == "selected").count(), 1, "its row alone says so");
}
