//! The drawing tools of a window (PLAT-79): one set of buttons with no, one and several timelines, the time range off
//! without one, and a tool that is armed by its button and stays the timelines'.

use crate::views::beside;
use crate::{Page, Side, State, cycled, harness, settle};
use egui::accesskit::Toggled;
use egui::{Event, Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_areas_ui::tools::{self, WindowTool};
use sw_timeline_ui::TimelinePanel;
use ve_picture::armed_tool;

/// The buttons, as eventfull names them.
const RANGE: &str = "Select with Time range";
const RECTANGLE: &str = "Select with Rectangle";
const LASSO: &str = "Select with Lasso";
const BUTTONS: [&str; 4] = [RANGE, RECTANGLE, LASSO, "Select with Free stroke"];

/// A timeline with the window's tools under it.
fn window() -> Harness<'static, State> {
    let mut h = harness(cycled());
    h.state_mut().tools = true;
    settle(&mut h);
    h
}

/// Puts a second timeline beside the first.
fn add_timeline(h: &mut Harness<'static, State>) {
    beside(h, Side::Timeline(Box::new(TimelinePanel::default())));
    h.run_steps(2);
}

fn assert_one_set(h: &Harness<'_, State>, timelines: &str) {
    for label in BUTTONS {
        assert_eq!(h.query_all_by_label(label).count(), 1, "{label} with {timelines}");
    }
}

fn is_off(h: &Harness<'_, State>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

fn is_picked(h: &Harness<'_, State>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().toggled() == Some(Toggled::True)
}

fn click(h: &mut Harness<'_, State>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

/// A drag from `from` to `to`, a frame for each step.
fn drag(h: &mut Harness<'_, State>, from: Pos2, to: Pos2) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for event in [
        Event::PointerMoved(from),
        button(from, true),
        Event::PointerMoved(from.lerp(to, 0.5)),
        Event::PointerMoved(to),
        button(to, false),
    ] {
        h.event(event);
        h.step();
    }
}

#[test]
fn one_set_shows_with_no_one_and_several_timelines() {
    let mut h = window();
    assert_one_set(&h, "one timeline");
    assert!(BUTTONS.iter().all(|label| !is_off(&h, label)), "a timeline takes every tool");

    add_timeline(&mut h);
    assert_one_set(&h, "two timelines");
    assert!(!is_off(&h, RANGE));

    h.state_mut().side = None;
    h.state_mut().page = Page::Away;
    h.run_steps(3);
    assert_one_set(&h, "no timeline");
    assert!(BUTTONS.iter().all(|label| is_off(&h, label) == (*label == RANGE)), "the time range alone is off");
}

#[test]
fn the_time_range_that_is_off_says_why_and_does_nothing() {
    let mut h = window();
    click(&mut h, LASSO);
    // drawn with, so the lasso is no longer armed and the next click is the bar's
    drag(&mut h, pos2(300.0, 100.0), pos2(500.0, 200.0));
    h.state_mut().page = Page::Away;
    h.run_steps(3);
    click(&mut h, RANGE);
    assert_eq!(tools::picked(&h.ctx), WindowTool::Lasso, "a button that is off takes nothing");
    let why = WindowTool::Range.off(false).expect("it needs a timeline");
    // a click hides a card until the pointer comes again
    h.get_by_label(LASSO).hover();
    h.run_steps(3);
    h.get_by_label(RANGE).hover();
    h.run_steps(60);
    assert!(h.query_by_label_contains(why).is_some(), "its card says why");
}

#[test]
fn a_button_arms_its_tool_and_a_drag_leaves_it_picked() {
    let mut h = window();
    assert!(is_picked(&h, RANGE), "a window starts with the time range");
    click(&mut h, RECTANGLE);
    assert_eq!(armed_tool(&h.ctx), WindowTool::Rectangle.drawn());
    assert!(is_picked(&h, RECTANGLE));

    drag(&mut h, pos2(300.0, 100.0), pos2(500.0, 200.0));
    h.run_steps(2);
    assert_eq!(armed_tool(&h.ctx), None, "one drag anywhere, then the timelines draw");
    assert!(is_picked(&h, RECTANGLE), "the timelines keep the tool");

    // its button arms it again, though it is the one picked
    click(&mut h, RECTANGLE);
    assert_eq!(armed_tool(&h.ctx), WindowTool::Rectangle.drawn());
}

#[test]
fn a_window_without_a_bar_keeps_the_buttons_in_its_timeline() {
    let mut h = harness(cycled());
    settle(&mut h);
    assert_one_set(&h, "the timeline's own bar");
    click(&mut h, LASSO);
    assert_eq!(armed_tool(&h.ctx), WindowTool::Lasso.drawn(), "a click there arms the tool too");
    assert_eq!(tools::picked(&h.ctx), WindowTool::Lasso);
    assert!(is_picked(&h, LASSO));
}

#[test]
fn a_window_without_a_bar_arms_the_picked_tool_again() {
    let mut h = harness(cycled());
    settle(&mut h);
    click(&mut h, RECTANGLE);
    drag(&mut h, pos2(300.0, 100.0), pos2(500.0, 200.0));
    h.run_steps(2);
    assert_eq!(armed_tool(&h.ctx), None, "the drag used it");
    assert!(is_picked(&h, RECTANGLE), "the timeline keeps the tool");

    click(&mut h, RECTANGLE);
    assert_eq!(armed_tool(&h.ctx), WindowTool::Rectangle.drawn(), "the next drag draws anywhere again");
}
