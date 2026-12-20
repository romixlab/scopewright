//! The window's only timeline puts its readout bar in the app's bottom bar (TL-233): its transport, readout, tools and
//! width there, its own bar hidden; with two timelines side by side each keeps its own.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use ve_app::Layout;

use crate::open::{drop_at, over_lanes, sound, until};
use crate::ui::Settled;
use crate::ui::{app, app_laid};

/// The window's height in these tests.
const WINDOW_PX: f32 = 700.0;
/// A tool button's name, as eventfull's readout bar gives it (`TOOL_LABEL` and the tool's title).
const RANGE: &str = "Select with Time range";
const LASSO: &str = "Select with Lasso";
/// The width button's name before the width, as eventfull gives it (`WIDTH_LABEL`).
const WIDTH: &str = "view width";
/// The transport's buttons, as eventfull gives them (TL-237).
const PLAY: &str = "Play";
const PAUSE: &str = "Pause";
/// The app bar's slots of the timeline's parts, by their names.
const TRANSPORT: &str = "Timeline transport";
const READOUT: &str = "Timeline readout";
const TOOLS: &str = "Timeline tools";

/// The top of the app's bottom bar.
fn bar_top(h: &Harness<'_, Settled>) -> f32 {
    WINDOW_PX - ve_theme::Tokens::of(&h.ctx, egui::Theme::Light).chrome.bottom_bar
}

#[test]
fn one_timeline_puts_its_tools_and_width_in_the_app_bar() {
    let mut h = app();
    h.run_steps(4);
    let top = bar_top(&h);
    // one button of each, the app bar's: the timeline draws no bar of its own
    let range = h.get_by_label(RANGE).rect();
    assert!(range.min.y >= top - 0.5, "the tools sit in the app's bar: {range:?} under {top}");
    let width = h.get_by_label_contains(WIDTH);
    assert!(width.rect().min.y >= top - 0.5, "the width sits in the app's bar");
    assert!(width.accesskit_node().label().is_some_and(|l| l.contains("10 s")), "the timeline's width");

    h.get_by_label(LASSO).click();
    h.run_steps(3);
    assert_eq!(
        h.get_by_label(LASSO).accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "the timeline took the tool"
    );
    h.get_by_label_contains(WIDTH).click();
    h.run_steps(3);
    h.get_by_label("1 s").click();
    h.run_steps(4);
    let width = h.get_by_label_contains(WIDTH);
    assert!(width.accesskit_node().label().is_some_and(|l| l.contains("1 s")), "the timeline took the width");
}

/// Two timelines side by side on the Timeline page.
fn two_timelines() -> Layout {
    let timeline = || Layout::Widget(Box::new(sw_timeline_ui::TimelinePanel::default()));
    Layout::Horizontal(vec![(0.5, timeline()), (0.5, timeline())])
}

#[test]
fn two_timelines_keep_their_own_bars() {
    let mut h = app_laid(two_timelines);
    h.run_steps(4);
    let top = bar_top(&h);
    let tools: Vec<egui::Rect> = h.query_all_by_label(RANGE).map(|n| n.rect()).collect();
    assert_eq!(tools.len(), 2, "a tool strip per timeline: {tools:?}");
    assert!(tools.iter().all(|r| r.max.y < top), "each in its timeline, over the app's bar: {tools:?}");
    assert!(tools[0].center().x < tools[1].center().x, "one per side: {tools:?}");
    assert_eq!(h.query_all_by_label_contains(WIDTH).count(), 2, "a width per timeline");
    let plays: Vec<egui::Rect> = h.query_all_by_label(PLAY).map(|n| n.rect()).collect();
    assert_eq!(plays.len(), 2, "a transport per timeline: {plays:?}");
    assert!(plays.iter().all(|r| r.max.y < top), "each in its timeline, over the app's bar: {plays:?}");
    assert!(h.query_by_label(TRANSPORT).is_none(), "no transport slot in the app's bar");
}

/// A primary click at `pos`, which puts the timeline's cursor there.
fn click(h: &mut Harness<'static, Settled>, pos: egui::Pos2) {
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        let button = egui::PointerButton::Primary;
        h.event(egui::Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
}

/// With the cursor on a track, its field sits in the app bar's left, before the tools.
#[test]
fn one_timeline_puts_its_cursor_readout_at_the_app_bar_s_left_of_its_tools() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = app();
    assert!(h.query_by_label(READOUT).is_none(), "no cursor, no field: no readout slot");
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, sound(dir.path(), "tone.wav"));
    until(&mut h, "the track shows", |h| h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_none());
    click(&mut h, pos);
    until(&mut h, "the readout shows", |h| h.query_by_label(READOUT).is_some());
    let readout = h.get_by_label(READOUT).rect();
    assert!(readout.min.y >= bar_top(&h) - 0.5, "the readout sits in the app's bar: {readout:?}");
    let tools = h.get_by_label(TOOLS).rect();
    assert!(readout.max.x < tools.min.x, "the readout left of the tools: {readout:?}, {tools:?}");
}

/// The transport sits first in the app bar's left, before the readout, and plays the timeline.
#[test]
fn one_timeline_puts_its_transport_first_in_the_app_bar_and_it_plays() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = app();
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, sound(dir.path(), "tone.wav"));
    until(&mut h, "the track shows", |h| h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_none());
    click(&mut h, pos);
    until(&mut h, "the readout shows", |h| h.query_by_label(READOUT).is_some());
    let play = h.get_by_label(PLAY).rect();
    assert!(play.min.y >= bar_top(&h) - 0.5, "one Play, the app bar's: {play:?}");
    let (transport, readout) = (h.get_by_label(TRANSPORT).rect(), h.get_by_label(READOUT).rect());
    assert!(transport.contains_rect(play), "Play in the transport's slot: {play:?} in {transport:?}");
    assert!(transport.max.x <= readout.min.x, "the transport left of the readout: {transport:?}, {readout:?}");

    h.get_by_label(PLAY).click();
    until(&mut h, "the timeline plays", |h| h.query_by_label(PAUSE).is_some());
    let pause = h.get_by_label(PAUSE).rect();
    assert!(pause.min.y >= bar_top(&h) - 0.5, "Pause in the app's bar: {pause:?}");
}
