//! A field is dragged by its name (TL-383): from a pinned card or the head of a column onto a lane, past the last lane, or
//! onto an axis of an XY view. A place that does not take it says why, a menu does the same, and an undo takes it back.

use crate::own_types::{choose_by_command, with_items_in};
use crate::record::Bench;
use crate::views::beside;
use crate::{Side, State, settle};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::num::{NonZeroU16, NonZeroU32};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{FieldViewsOwned, Fields as _, History as _, Session as _, SplitChoiceOwned, XyAxis};
use sw_api_types::{FieldRefOwned, SeriesChannel, TrackId, TrackPair, TrackRef};
use sw_capture::eventfull_store::LaneTrack;
use sw_capture::{SeriesTrack, Tick, TrackHints};
use sw_timeline_ui::{EventTableWidget, XyWidget};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Magnitude;
use ww_tape::Element;

/// Against a hang only: a command is answered within a few frames.
const FRAMES_MAX: usize = 256;
/// A window with room for a view beside the timeline.
const WIDE: [f32; 2] = [1_400.0, 560.0];
/// When the item starts whose card is pinned: its limit is 20.
const ITEM_NS: i64 = 2_000_000_000;
/// The field of its limit, as the card and the table name it on the track "status".
const LIMIT: &str = "status: limit";
/// The lane of another number without a unit, as it tells what it shows.
const HOLD: &str = "drive.Hold: 40";
/// How long the pointer rests until a card is up, in frames.
const REST_FRAMES: usize = 90;

/// The timeline of the items with two lanes of their parts, so room is left past them.
fn window() -> (Bench, Harness<'static, State>, TrackId) {
    let (bench, mut h, track) = with_items_in(WIDE);
    let paths = ["mode", "drive.Hold"].map(|path| MaxLen::new(path.to_owned()).expect("short"));
    choose_by_command(&bench, track, SplitChoiceOwned::Only { paths: MaxLen::new(paths.to_vec()).expect("two") });
    settle(&mut h);
    (bench, h, track)
}

/// The fields put into views, as an agent reads them.
fn views(bench: &Bench) -> FieldViewsOwned {
    let served = bench.commands.clone().served();
    bench.run(async { served.session().fields().list(&CallContext::local()).await }).expect("read")
}

/// The tracks and paths that each lane of fields draws.
fn lanes(bench: &Bench) -> Vec<Vec<String>> {
    let path = |field: &FieldRefOwned| match field {
        FieldRefOwned::Track { path, .. } => path.as_str().to_owned(),
        other => panic!("a field of a track: {other:?}"),
    };
    views(bench).lanes.iter().map(|lane| lane.fields.iter().map(path).collect()).collect()
}

/// Steps the window and the session until `is_so`.
#[track_caller]
fn until(h: &mut Harness<'_, State>, bench: &Bench, what: &str, is_so: impl Fn(&Harness<'_, State>) -> bool) {
    for _ in 0..FRAMES_MAX {
        if is_so(h) {
            return;
        }
        bench.run(tokio::task::yield_now());
        h.step();
    }
    panic!("{what}: never; {:?}, {:?}", h.state().panel.error(), views(bench));
}

fn undo(bench: &Bench) {
    let served = bench.commands.clone().served();
    bench.run(async { served.session().history().undo(&CallContext::local()).await }).expect("one step");
}

/// Where the time `ns` is on the lane of `track`.
fn on_lane(h: &Harness<'_, State>, track: TrackId, ns: i64) -> Pos2 {
    let lane = h.state().panel.lane_rect(track).expect("on screen");
    let time = |x: f32| {
        let at = sw_timeline_ui::time_at(&h.ctx, pos2(x, lane.center().y)).expect("the lane maps time");
        at.raw() as f64
    };
    let (left, right) = (lane.left() + 1.0, lane.right() - 1.0);
    let (from, to) = (time(left), time(right));
    let share = (ns as f64 - from) / (to - from);
    assert!((0.0..=1.0).contains(&share), "{ns} ns is in view: {from} to {to}");
    pos2((right - left).mul_add(share as f32, left), lane.center().y)
}

/// Pins the card of the item at [ITEM_NS]; its field `name` can be dragged from then on.
fn pin(h: &mut Harness<'_, State>, bench: &Bench, track: TrackId, name: &str) {
    let at = on_lane(h, track, ITEM_NS);
    h.hover_at(at);
    h.run_steps(REST_FRAMES);
    h.key_press(Key::P);
    until(h, bench, "the card is pinned with its fields", |h| named(h, name).is_some());
}

/// The middle of the name `name` of a field that can be dragged.
fn named(h: &Harness<'_, State>, name: &str) -> Option<Pos2> {
    let own = |node: &egui_kittest::Node<'_>| node.accesskit_node().role() == Role::Button;
    let found = h.query_all_by_label(name).find(own)?;
    Some(found.rect().center())
}

fn button(h: &mut Harness<'_, State>, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

/// Takes what is at `from` with the pointer and holds it over `to`.
fn carry(h: &mut Harness<'_, State>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run_steps(2);
    button(h, from, true);
    for share in [0.3, 0.6, 1.0] {
        h.hover_at(from.lerp(to, share));
        h.step();
    }
    h.run_steps(2);
}

/// Lets go at `at`.
fn drop_at(h: &mut Harness<'_, State>, at: Pos2) {
    button(h, at, false);
    h.run_steps(2);
}

/// The place on the lane that says `told` which is far from `card`, so the card does not cover it.
fn clear_of(h: &Harness<'_, State>, told: &str, card: Pos2) -> Pos2 {
    let lane = h.get_by_label(told).rect();
    let x = if card.x > lane.center().x {
        lane.left() + 6.0
    } else {
        lane.right() - 6.0
    };
    pos2(x, lane.center().y)
}

/// Just above the lower edge of the timeline, far from `card`.
fn past_lanes(h: &Harness<'_, State>, card: Pos2) -> Pos2 {
    let area = h.state().panel.lanes_rect().expect("drawn");
    let x = if card.x > area.center().x {
        area.left() + 6.0
    } else {
        area.right() - 6.0
    };
    pos2(x, area.bottom() - 6.0)
}

#[test]
fn a_field_of_a_card_goes_over_a_graph_of_its_unit_and_one_undo_takes_it_back() {
    let (bench, mut h, track) = window();
    pin(&mut h, &bench, track, LIMIT);
    let from = named(&h, LIMIT).expect("in the card");
    let to = clear_of(&h, HOLD, from);
    carry(&mut h, from, to);
    assert!(h.query_by_label_contains("Draws it over").is_some(), "the lane says what a drop does");
    assert!(views(&bench).lanes.is_empty(), "nothing before the drop");
    drop_at(&mut h, to);
    until(&mut h, &bench, "both in one lane", |_| lanes(&bench) == [["drive.Hold", "limit"]]);
    until(&mut h, &bench, "the lane tells both", |h| h.query_by_label_contains("limit: 20").is_some());
    assert!(h.query_by_label(HOLD).is_some(), "the graph of the timeline stays as it was");

    undo(&bench);
    until(&mut h, &bench, "undone", |h| {
        lanes(&bench).is_empty() && h.query_by_label_contains("limit: 20").is_none()
    });
}

#[test]
fn a_field_dropped_past_the_last_lane_gets_a_lane_which_takes_another_and_is_removed_by_one_undo() {
    let (bench, mut h, track) = window();
    pin(&mut h, &bench, track, LIMIT);
    let from = named(&h, LIMIT).expect("in the card");
    let to = past_lanes(&h, from);
    carry(&mut h, from, to);
    assert!(h.query_by_label("Shows it in a new lane").is_some());
    drop_at(&mut h, to);
    until(&mut h, &bench, "a lane of its own", |_| lanes(&bench) == [["limit"]]);
    until(&mut h, &bench, "it draws", |h| h.query_by_label_contains("limit: 20").is_some());
    assert_eq!(h.state().panel.error(), None);
    undo(&bench);
    until(&mut h, &bench, "undone", |_| lanes(&bench).is_empty());
}

#[test]
fn a_lane_that_cannot_take_the_field_says_why_and_a_drop_there_does_nothing() {
    let (bench, mut h, track) = window();
    pin(&mut h, &bench, track, LIMIT);
    let from = named(&h, LIMIT).expect("in the card");
    let to = clear_of(&h, "mode: Idle, Run", from);
    carry(&mut h, from, to);
    assert!(h.query_by_label_contains("Not here: The lane shows states or text").is_some(), "why it does not");
    drop_at(&mut h, to);
    h.run_steps(4);
    assert!(h.query_by_label_contains("Not here").is_none(), "gone with the drag");
    bench.run(tokio::task::yield_now());
    assert!(views(&bench).lanes.is_empty(), "nothing changed");
}

#[test]
fn the_menu_of_a_field_shows_it_in_a_lane_as_a_drag_does() {
    let (bench, mut h, track) = window();
    pin(&mut h, &bench, track, LIMIT);
    let at = named(&h, LIMIT).expect("in the card");
    h.hover_at(at);
    button(&mut h, at, true);
    button(&mut h, at, false);
    h.run_steps(2);
    let axis = h.get_by_label("Put on the X axis");
    assert!(axis.accesskit_node().is_disabled(), "no XY view is on screen, and the entry stays in sight");
    h.get_by_label("Show as a lane").click();
    until(&mut h, &bench, "a lane of its own", |_| lanes(&bench) == [["limit"]]);
}

#[test]
fn the_head_of_a_column_is_dragged_from_the_event_table_onto_the_timeline() {
    let (bench, mut h, track) = window();
    let lanes_read = bench.commands.captures().lanes().expect("read");
    let run = lanes_read.get(LaneTrack::of(track)).expect("the track").run;
    beside(&mut h, Side::Table(Box::new(EventTableWidget::on(TrackRef { run, track }))));
    let half = WIDE[0] / 2.0;
    let head = h.query_all_by_label("on").find(|node| node.rect().left() > half).expect("the column's head");
    let from = head.rect().center();
    let to = past_lanes(&h, from);
    carry(&mut h, from, to);
    assert!(h.query_by_label("Shows it in a new lane").is_some());
    drop_at(&mut h, to);
    until(&mut h, &bench, "the state has a lane", |_| lanes(&bench) == [["on"]]);
}

/// Two series of a second from [ITEM_NS] on, while the limit of the items is 20.
fn series(bench: &Bench) -> TrackPair {
    let captures = bench.commands.captures();
    let mut capture = captures.begin(2).expect("a run");
    let mut add = |label: &str, samples: &[f32]| {
        let shape = SeriesTrack {
            label,
            dimensions: &[],
            channels: NonZeroU16::MIN,
            element: Element::F32,
            rate: NonZeroU32::new(100).expect("not 0"),
            scale: Magnitude::ONE,
        };
        let (track, mut writer) = capture.add_series(&shape, Tick(ITEM_NS), TrackHints::default()).expect("a track");
        writer.push_samples(samples).expect("written");
        track
    };
    let turn: Vec<f32> = (0_u8..50).map(|n| std::f32::consts::TAU * f32::from(n) / 50.0).collect();
    let across = add("across", &turn.iter().map(|angle| angle.cos()).collect::<Vec<_>>());
    let up = add("up", &turn.iter().map(|angle| angle.sin()).collect::<Vec<_>>());
    let channel = |track| SeriesChannel { run: capture.id(), track, channel: 0 };
    let pair = TrackPair { x: channel(across), y: channel(up) };
    captures.show(capture.id()).expect("on their tracks");
    capture.close().expect("closed");
    pair
}

/// Where the path of the XY view starts across.
fn first_across(h: &Harness<'_, State>) -> Option<f64> {
    match &h.state().side {
        Some(Side::Xy(xy)) => Some(xy.path()?.path.point(0)?[0]),
        _ => None,
    }
}

#[test]
fn a_field_dropped_on_an_axis_of_an_xy_view_draws_there_until_a_click_or_an_undo() {
    let (bench, mut h, track) = window();
    let pair = series(&bench);
    settle(&mut h);
    beside(&mut h, Side::Xy(Box::new(XyWidget::on(pair))));
    assert!(first_across(&h).is_some_and(|x| (x - 1.0).abs() < 0.01), "the cosine at first");
    pin(&mut h, &bench, track, LIMIT);
    let from = named(&h, LIMIT).expect("in the card");
    let lowest = match &h.state().side {
        // three quarters of a turn: the sine is least
        Some(Side::Xy(xy)) => xy.screen_of(37).expect("drawn"),
        _ => panic!("an XY view beside the timeline"),
    };
    carry(&mut h, from, lowest);
    assert!(h.query_by_label("Put on the X axis").is_some(), "the lower edge is the X axis");
    drop_at(&mut h, lowest);
    until(&mut h, &bench, "the axis has the field", |_| views(&bench).axes.len() == 1);
    let axes = views(&bench).axes;
    let on = axes.first().expect("one");
    assert_eq!((on.view, on.axis), (pair, XyAxis::X));
    until(&mut h, &bench, "the limit is drawn across", |h| {
        first_across(h).is_some_and(|x| (x - 20.0).abs() < 0.01)
    });

    h.get_by_label_contains("limit ✕").click();
    until(&mut h, &bench, "the channel is back", |_| views(&bench).axes.is_empty());
    until(&mut h, &bench, "and drawn", |h| first_across(h).is_some_and(|x| (x - 1.0).abs() < 0.01));
    undo(&bench);
    until(&mut h, &bench, "the click is undone", |_| views(&bench).axes.len() == 1);
}
