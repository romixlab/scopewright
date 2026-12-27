//! The window's only timeline puts its readout bar in the app's bottom bar (TL-233): its readout, tools and width
//! there beside the bar's own transport (TL-286), its own bar hidden; with two timelines side by side each keeps its
//! own, and the window has one set of tools (PLAT-79).

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use scopewright::pages::Page;
use ve_app::Layout;

use crate::open::{drop_at, over_lanes, sound, until};
use crate::ui::Settled;
use crate::ui::{app, app_laid};

/// The window's height in these tests.
const WINDOW_PX: f32 = 700.0;
/// A window width with room for every part of the bottom bar.
const WIDE_PX: f32 = 1400.0;
/// The narrowest window that shows every tool of the bar.
const NARROW_PX: f32 = 1000.0;
/// A tool button's name, as eventfull's readout bar gives it (`TOOL_LABEL` and the tool's title).
const RANGE: &str = "Select with Time range";
const LASSO: &str = "Select with Lasso";
/// The width button's name before the width, as eventfull gives it (`WIDTH_LABEL`).
const WIDTH: &str = "view width";
/// The transport's buttons, as eventfull gives them (TL-237).
const PLAY: &str = "Play";
const PAUSE: &str = "Pause";
/// The title in a timeline's header.
const HEADER: &str = "Timeline";
/// The app bar's slots of the timeline's parts and of the window's tools, by their names.
const TRANSPORT: &str = "Transport";
const READOUT: &str = "Timeline readout";
const TOOLS: &str = "Drawing tools";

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
    assert!(width.accesskit_node().label().is_some_and(|l| l.contains("10.00 s")), "the timeline's width");

    h.get_by_label(LASSO).click();
    h.run_steps(3);
    assert_eq!(
        h.get_by_label(LASSO).accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "the timeline took the tool"
    );
    // the tool waits for a drag anywhere in the window: Escape gives it back, and the bar takes clicks again
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    h.get_by_label_contains(WIDTH).click();
    h.run_steps(3);
    h.get_by_label("1 s").click();
    h.run_steps(4);
    let width = h.get_by_label_contains(WIDTH);
    assert!(width.accesskit_node().label().is_some_and(|l| l.contains("1.00 s")), "the timeline took the width");
}

/// The timeline that comes back with its page never shows its own bar above the app's, not even in its first frame.
#[test]
fn a_timeline_that_comes_back_has_one_bar_from_its_first_frame() {
    let mut h = app();
    h.run_steps(4);
    h.state_mut().app_mut().show_page(Page::Devices);
    h.run_steps(4);
    assert!(h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_none(), "the page has no timeline");
    h.state_mut().app_mut().show_page(Page::Timeline);
    until(&mut h, "the timeline", |h| h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_some());
    assert_eq!(h.query_all_by_label(PLAY).count(), 1, "the app bar's transport alone");
    let width = h.get_by_label_contains(WIDTH).rect();
    assert!(width.min.y >= bar_top(&h) - 0.5, "the app's bar has the timeline's width: {width:?}");
}

/// Two timelines side by side on the Timeline page.
fn two_timelines() -> Layout {
    let timeline = || Layout::Widget(Box::new(sw_timeline_ui::TimelinePanel::default()));
    Layout::Horizontal(vec![(0.5, timeline()), (0.5, timeline())])
}

#[test]
fn two_timelines_keep_their_own_bars_and_share_the_tools() {
    let mut h = app_laid(two_timelines);
    h.run_steps(4);
    let top = bar_top(&h);
    let tools: Vec<egui::Rect> = h.query_all_by_label(RANGE).map(|n| n.rect()).collect();
    assert_eq!(tools.len(), 1, "one set of tools for the window (PLAT-79): {tools:?}");
    assert!(tools[0].min.y >= top - 0.5, "in the app's bar: {tools:?}");
    assert_eq!(h.query_all_by_label_contains(WIDTH).count(), 2, "a width per timeline");
    let plays: Vec<egui::Rect> = h.query_all_by_label(PLAY).map(|n| n.rect()).collect();
    let (own, bar): (Vec<egui::Rect>, Vec<egui::Rect>) = plays.into_iter().partition(|r| r.max.y <= top + 0.5);
    assert_eq!(own.len(), 2, "a transport per timeline: {own:?}");
    assert_eq!(bar.len(), 1, "and the app bar's, which always shows: {bar:?}");
}

/// The keys go to the timeline whose header was clicked last (TL-316): Space plays that one.
#[test]
fn a_click_on_a_tile_header_makes_its_timeline_the_active_one() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = app_laid(two_timelines);
    h.set_size(egui::vec2(WIDE_PX, WINDOW_PX));
    h.run_steps(4);
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, sound(dir.path(), "tone.wav"));
    until(&mut h, "the track shows", |h| h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_none());
    let top = bar_top(&h);
    // the buttons of the two timelines' own bars, left to right
    let own = |h: &Harness<'_, Settled>, label: &str| {
        let mut at: Vec<f32> = h
            .query_all_by_label(label)
            .map(|n| n.rect())
            .filter(|r| r.max.y <= top + 0.5)
            .map(|r| r.min.x)
            .collect();
        at.sort_by(f32::total_cmp);
        at
    };
    let plays = own(&h, PLAY);
    assert_eq!(plays.len(), 2, "a transport per timeline: {plays:?}");
    let mut headers: Vec<egui::Pos2> = h.query_all_by_label(HEADER).map(|n| n.rect().center()).filter(|at| at.y < pos.y).collect();
    headers.sort_by(|a, b| a.x.total_cmp(&b.x));
    // the pages' list has the page's name too
    let headers = headers.split_off(headers.len().saturating_sub(plays.len()));
    for (header, play) in headers.into_iter().zip(plays) {
        click(&mut h, header);
        // the tab is drawn after the timelines: they learn of the click in the frame after it
        h.step();
        h.key_press(egui::Key::Space);
        until(&mut h, "one plays", |h| !own(h, PAUSE).is_empty());
        assert_eq!(own(&h, PAUSE), [play], "the timeline under the header clicked, {header:?}");
        h.key_press(egui::Key::Space);
        until(&mut h, "it pauses", |h| own(h, PAUSE).is_empty());
    }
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
    // room for every part: a narrower bar folds its right end first
    h.set_size(egui::vec2(WIDE_PX, WINDOW_PX));
    h.run_steps(2);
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

/// The app bar's transport sits first at its left, before the readout, and plays the timeline.
#[test]
fn one_timeline_puts_its_transport_first_in_the_app_bar_and_it_plays() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = app();
    // room for every part: a narrower bar folds its right end first
    h.set_size(egui::vec2(WIDE_PX, WINDOW_PX));
    h.run_steps(2);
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

/// In a window of 1000 px the transport takes its narrow form, and the tools keep their place beside it (TL-356).
#[test]
fn a_narrow_window_keeps_the_tools_beside_the_transport() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = app();
    h.set_size(egui::vec2(NARROW_PX, WINDOW_PX));
    h.run_steps(2);
    assert!(h.query_by_label(TOOLS).is_some(), "the tools show over an empty session");
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, sound(dir.path(), "tone.wav"));
    until(&mut h, "the track shows", |h| h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_none());
    h.run_steps(2);
    let (transport, tools) = (h.get_by_label(TRANSPORT).rect(), h.get_by_label(TOOLS).rect());
    assert!(transport.max.x <= tools.min.x, "the tools right of the transport: {transport:?}, {tools:?}");
}
