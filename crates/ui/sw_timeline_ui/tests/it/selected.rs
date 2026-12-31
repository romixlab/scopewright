//! What a selection of the timeline offers (PLAT-79): a drawing whole on the lanes becomes it, the first one of a tool
//! opens the menu, the right click has the same entries, and the app gets what it is to do.

use crate::ask::{Bench, TALL, TILE, at_rest, gives, selection, session};
use crate::comments::drag;
use crate::session::TestSession;
use crate::span::right_click;
use crate::spectrogram::choose;
use crate::{State, harness_stepped};
use egui::{Key, Modifiers, Pos2, Rect, ViewportId, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_view::{Selection, Window};
use sw_across::WindowId;
use sw_api_types::{TargetOwned, TrackId};
use sw_areas_ui::menu::Choice;
use sw_areas_ui::tools::{self, WindowTool};
use sw_capture::{Tick, TickSpan};
use sw_timeline_ui::{
    HostOffer, TimelinePanel, drawing_taken, offer_drawing, offer_on_selections, selected_elsewhere, take_agent_wanted, take_area_made,
    take_area_wanted,
};
use ve_picture::{Outline, Tool};

/// The entries of the menu for a selection and one agent, in their order.
const ENTRIES: [&str; 4] = ["Comment", "Send to Claude", "Prepare a bug report", "Copy picture"];

/// A window with the lanes of `commands`, at rest.
fn window(commands: &TestSession) -> Harness<'static, State> {
    let mut h = harness_stepped(commands.clone(), TimelinePanel::default(), (TALL, 1.0 / 60.0));
    at_rest(&mut h, |state| &state.panel);
    h
}

/// The point at a part of the lane of `track` along and across.
fn at(h: &Harness<'static, State>, track: TrackId, (along, across): (f32, f32)) -> Pos2 {
    let lane = h.state().panel.lane_rect(track).expect("on screen");
    pos2(lane.left() + lane.width() * along, lane.top() + lane.height() * across)
}

/// The rectangle from `from` to `to`, parts of the lane of `track`.
fn rectangle(h: &Harness<'static, State>, track: TrackId, (from, to): ((f32, f32), (f32, f32))) -> Outline {
    Outline::new(ViewportId::ROOT, Tool::Rectangle, &[at(h, track, from), at(h, track, to)]).expect("no click")
}

/// Offers `outline` as the app does at the release, and draws until it is decided: whether a timeline took it.
fn offered(h: &mut Harness<'static, State>, outline: &Outline, is_first: bool) -> bool {
    offer_drawing(&h.ctx, WindowId::of(&h.ctx), (outline, is_first));
    for _ in 0..8 {
        h.step();
        if let Some(is_taken) = drawing_taken(&h.ctx) {
            // the shape is selected in the next frame, and its menu shows in the one after
            h.run_steps(4);
            return is_taken;
        }
    }
    panic!("never decided");
}

fn escape(h: &mut Harness<'static, State>) {
    h.key_press_modifiers(Modifiers::NONE, Key::Escape);
    h.run_steps(3);
}

fn has_menu(h: &Harness<'static, State>) -> bool {
    h.query_by_label("Copy picture").is_some()
}

/// Whether the entry `label` of the open menu can be used.
fn is_on(h: &Harness<'static, State>, label: &str) -> bool {
    !h.get_by_label(label).accesskit_node().is_disabled()
}

/// Shows a time long after the data, as a live view does that leaves the selection behind.
fn move_away(h: &mut Harness<'static, State>, commands: &TestSession) {
    let clock = commands.captures().clock().clone();
    let span = TickSpan::new(Tick(100_000_000_000), Tick(101_000_000_000)).expect("in order");
    let window = Window::of_ticks(&clock, span).expect("a second");
    let context = sw_timeline_ui::view_context(&h.ctx, clock.key());
    context.update(|shared| shared.window = Some(window)).expect("moved");
    h.run_steps(3);
    assert_eq!(h.state().panel.window(), Some(window), "the lanes moved");
}

/// An app that can do all of it.
fn able() -> HostOffer {
    HostOffer {
        start_agent: Ok(()),
        report: Ok(()),
        picture: Ok(()),
        video: Ok(()),
    }
}

#[test]
fn a_drawing_on_the_lanes_is_the_timelines_selection_and_the_first_opens_the_menu() {
    let bench = Bench::new(&["A1", "A2"]);
    let mut h = window(&bench.commands);
    let first = rectangle(&h, bench.track(0), ((0.3, 0.2), (0.5, 0.8)));
    assert!(offered(&mut h, &first, true), "whole on the lanes");
    let selected = selection(&h.ctx, &bench.commands);
    assert_eq!(selected.shape().expect("the drawn shape").tracks(), [bench.track(0)]);
    for entry in ENTRIES {
        assert!(h.query_by_label(entry).is_some(), "{entry}");
    }

    escape(&mut h);
    assert!(!has_menu(&h), "Escape closes the menu");
    assert_eq!(selection(&h.ctx, &bench.commands), selected, "and leaves the selection");

    let second = rectangle(&h, bench.track(1), ((0.6, 0.2), (0.8, 0.8)));
    assert!(offered(&mut h, &second, false));
    let selected = selection(&h.ctx, &bench.commands);
    assert_eq!(selected.shape().expect("the drawn shape").tracks(), [bench.track(1)]);
    assert!(!has_menu(&h), "a later drawing opens none");
    escape(&mut h);
    assert!(selection(&h.ctx, &bench.commands).is_empty(), "Escape ends the selection");
}

#[test]
fn a_drawing_partly_beside_the_lanes_is_the_apps_and_ends_the_selection() {
    let bench = Bench::new(&["A1"]);
    let mut h = window(&bench.commands);
    let whole = rectangle(&h, bench.track(0), ((0.3, 0.2), (0.5, 0.8)));
    assert!(offered(&mut h, &whole, false));
    assert!(!selection(&h.ctx, &bench.commands).is_empty());

    // from the lane's head into the lane
    let partly = rectangle(&h, bench.track(0), ((-0.05, 0.2), (0.2, 0.8)));
    assert!(!offered(&mut h, &partly, true));
    assert!(!has_menu(&h), "the app shows its own menu");
    assert!(selection(&h.ctx, &bench.commands).is_empty(), "the app has one selection at a time");
}

#[test]
fn a_selection_on_a_timeline_ends_the_apps_area_once() {
    let bench = Bench::new(&["A1"]);
    let mut h = window(&bench.commands);
    let lane = bench.track(0);
    let range = |h: &mut Harness<'static, State>, from: f32, to: f32| {
        let (from, to) = (at(h, lane, (from, 0.5)), at(h, lane, (to, 0.5)));
        drag(h, from, to);
        h.run_steps(3);
    };
    range(&mut h, 0.1, 0.2);
    assert!(!selected_elsewhere(&h.ctx), "the app had no area");

    // from the lane's head into the lane: the app's
    let partly = rectangle(&h, lane, ((-0.05, 0.2), (0.2, 0.8)));
    assert!(!offered(&mut h, &partly, false));
    assert!(!selected_elsewhere(&h.ctx), "the area is the only one");

    range(&mut h, 0.3, 0.5);
    assert!(selected_elsewhere(&h.ctx), "the range is the only one now");
    assert!(!selected_elsewhere(&h.ctx), "told once");

    range(&mut h, 0.6, 0.8);
    assert!(!selected_elsewhere(&h.ctx), "there was no area since");
}

#[test]
fn the_first_time_range_after_its_tool_was_taken_opens_the_menu() {
    let bench = Bench::new(&["A1"]);
    let mut h = window(&bench.commands);
    let lane = bench.track(0);
    let range = |h: &mut Harness<'static, State>, from: f32, to: f32| {
        let (from, to) = (at(h, lane, (from, 0.5)), at(h, lane, (to, 0.5)));
        drag(h, from, to);
        h.run_steps(3);
    };
    range(&mut h, 0.1, 0.2);
    assert!(!selection(&h.ctx, &bench.commands).is_empty());
    assert!(!has_menu(&h), "no tool was taken");

    tools::take(&h.ctx, WindowTool::Range, true).expect("the window shows a timeline");
    range(&mut h, 0.3, 0.5);
    assert!(has_menu(&h), "the first");
    escape(&mut h);
    range(&mut h, 0.6, 0.8);
    assert!(!has_menu(&h), "a later one");
    assert!(!selection(&h.ctx, &bench.commands).is_empty());
}

#[test]
fn the_menu_beside_a_drawing_hands_it_to_the_agent() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let bench = Bench::of_file(dir.path());
    let mut h = window(&bench.commands);
    let outline = rectangle(&h, bench.track(0), ((0.3, 0.2), (0.5, 0.8)));
    assert!(offered(&mut h, &outline, true));
    gives(&mut h, &bench, "Send to Claude");
    assert!(bench.prompt.lines()[0].contains("Sound, "), "{:?}", bench.prompt.lines());
    assert!(!has_menu(&h), "the choice closed it");
}

#[test]
fn the_menu_stays_where_it_opened_when_the_lanes_move_the_selection_away() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let bench = Bench::of_file(dir.path());
    let mut h = window(&bench.commands);
    let outline = rectangle(&h, bench.track(0), ((0.3, 0.2), (0.5, 0.8)));
    assert!(offered(&mut h, &outline, true));
    let before = h.get_by_label("Comment").rect();

    move_away(&mut h, &bench.commands);
    assert_eq!(h.get_by_label("Comment").rect(), before, "not under another entry than the one aimed at");
    gives(&mut h, &bench, "Send to Claude");
    assert!(!has_menu(&h), "the choice closed it");
}

#[test]
fn a_project_never_saved_has_its_link_entries_off() {
    let bench = Bench::new(&["A1"]);
    let mut h = window(&bench.commands);
    let outline = rectangle(&h, bench.track(0), ((0.3, 0.2), (0.5, 0.8)));
    assert!(offered(&mut h, &outline, true));
    choose(&mut h, "Copy link");
    h.run_steps(2);
    assert_eq!(["Without the path", "With the path on this PC"].map(|entry| is_on(&h, entry)), [false; 2]);
}

#[test]
fn a_right_click_has_the_same_entries_and_says_what_the_app_cannot_do() {
    let bench = Bench::new(&["A1"]);
    let mut h = window(&bench.commands);
    let outline = rectangle(&h, bench.track(0), ((0.3, 0.2), (0.5, 0.8)));
    assert!(offered(&mut h, &outline, false));
    let middle = outline.bounds().center();
    right_click(&mut h, middle);
    let on = ENTRIES.map(|entry| is_on(&h, entry));
    assert_eq!(on, [true, true, false, false], "the app did not say that it reports or copies");

    offer_on_selections(&h.ctx, able());
    h.run_steps(2);
    assert_eq!(ENTRIES.map(|entry| is_on(&h, entry)), [true; 4]);
    choose(&mut h, "Prepare a bug report");
    let wanted = take_area_wanted(&h.ctx).expect("the app is to report it");
    assert_eq!((wanted.choice, wanted.session), (Choice::Report, bench.commands.focused()));
    assert_eq!(wanted.outline, outline, "the line as drawn");
    assert_eq!(take_area_wanted(&h.ctx), None, "once");
}

#[test]
fn the_picture_of_a_time_range_is_the_rectangle_of_its_lanes() {
    let bench = Bench::new(&["A1"]);
    let mut h = window(&bench.commands);
    offer_on_selections(&h.ctx, able());
    let (from, to) = (at(&h, bench.track(0), (0.3, 0.5)), at(&h, bench.track(0), (0.5, 0.5)));
    drag(&mut h, from, to);
    h.run_steps(2);
    right_click(&mut h, from + (to - from) / 2.0);
    choose(&mut h, "Copy picture");
    let wanted = take_area_wanted(&h.ctx).expect("the app is to copy it");
    assert_eq!(wanted.choice, Choice::CopyPicture);
    let (shown, lane): (Rect, _) = (wanted.outline.bounds(), h.state().panel.lane_rect(bench.track(0)).expect("on screen"));
    // a drag may snap to a sample or an edge near its ends
    let near = |a: f32, b: f32| (a - b).abs() < 12.0;
    assert!(near(shown.left(), from.x) && near(shown.right(), to.x), "{shown} of {from} to {to}");
    assert!(near(shown.top(), lane.top()) && near(shown.bottom(), lane.bottom()), "{shown} on {lane}");
}

#[test]
fn a_selection_is_told_at_its_release_and_an_entry_chosen_later_names_it() {
    let bench = Bench::new(&["A1"]);
    let mut h = window(&bench.commands);
    offer_on_selections(&h.ctx, able());
    let (from, to) = (at(&h, bench.track(0), (0.3, 0.5)), at(&h, bench.track(0), (0.5, 0.5)));
    drag(&mut h, from, to);
    let range = take_area_made(&h.ctx).expect("told at the release");
    assert_eq!((range.session, range.window), (bench.commands.focused(), WindowId::of(&h.ctx)));
    assert!(range.outline.bounds().contains(from + (to - from) / 2.0), "{:?}", range.outline);
    assert_eq!(take_area_made(&h.ctx), None, "once");

    let outline = rectangle(&h, bench.track(0), ((0.6, 0.2), (0.8, 0.8)));
    assert!(offered(&mut h, &outline, true));
    let made = take_area_made(&h.ctx).expect("a drawing taken is told too");
    assert_eq!(made.outline, outline);
    assert_ne!(made.number, range.number);

    move_away(&mut h, &bench.commands);
    choose(&mut h, "Copy picture");
    let wanted = take_area_wanted(&h.ctx).expect("its picture is from the release");
    assert_eq!((wanted.number, wanted.outline, wanted.window), (made.number, made.outline, made.window));
}

#[test]
fn a_selection_no_release_made_has_the_number_of_none() {
    let bench = Bench::new(&["A1"]);
    let mut h = window(&bench.commands);
    offer_on_selections(&h.ctx, able());
    let (from, to) = (at(&h, bench.track(0), (0.3, 0.5)), at(&h, bench.track(0), (0.5, 0.5)));
    drag(&mut h, from, to);
    h.run_steps(2);
    let made = take_area_made(&h.ctx).expect("told at the release");
    let selected = selection(&h.ctx, &bench.commands);

    // as an agent does: nothing, then the same range again
    let context = sw_timeline_ui::view_context(&h.ctx, bench.commands.captures().clock().key());
    for given in [Selection::default(), selected] {
        context.update(|shared| shared.selection = given).expect("selected");
        h.run_steps(2);
    }
    assert_eq!(take_area_made(&h.ctx), None, "no release made it");
    right_click(&mut h, from + (to - from) / 2.0);
    choose(&mut h, "Copy picture");
    let wanted = take_area_wanted(&h.ctx).expect("the app is to copy it");
    assert_eq!(wanted.number, 0, "not {}", made.number);
}

#[test]
fn without_an_agent_the_app_starts_one_for_the_selection() {
    let (commands, lanes) = session(&["A1"]);
    let track = lanes[0].0;
    let mut h = window(&commands);
    let outline = rectangle(&h, track, ((0.3, 0.2), (0.5, 0.8)));
    assert!(offered(&mut h, &outline, false));
    let middle = outline.bounds().center();
    right_click(&mut h, middle);
    assert!(!is_on(&h, "Send to agent"), "the app cannot start one");

    offer_on_selections(&h.ctx, able());
    h.run_steps(2);
    choose(&mut h, "Start an agent");
    let (project, what) = take_agent_wanted(&h.ctx).expect("the app is to start one");
    assert_eq!(project, commands.focused());
    assert!(
        matches!(&what.target, TargetOwned::Stretch { track: on, .. } if on.track == track),
        "{:?}",
        what.target
    );
    assert_eq!(commands.agents_here().iter().find(|(tile, _)| *tile == TILE), None, "none sits there yet");
}
