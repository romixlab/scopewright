//! The Inspector lists what every track says at the playhead (TL-382).

use crate::keep::until;
use crate::opens_on_span::HourClock;
use crate::settled::TestSession;
use crate::ui::{Settled, app_on, open_inspector};
use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{CursorId, FieldRefOwned, SelectionOwned, SessionTime, TimeRange, TrackRef};
use sw_api::sw_capture_api::{Capture as _, MadeItemOwned, MadeValueOwned, NewTrackOwned, NewTracksOwned, TrackKind};
use sw_api::sw_session_api::{Fields as _, Session as _};
use sw_api::sw_view_api::View as _;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::exact_units::Unit as _;
use ww_si::units::Volt;
use ww_si::ww_numeric::NumericValue;
use ww_si::{AnyQuantityOwned, Nanos, Prefix, SIExprOwned};

type Window = Harness<'static, Settled>;

/// The rows of the list at 2 s.
const MODE: &str = "mode, busy, since 00:00:02.000";
const QUIET: &str = "quiet, –, nothing recorded";

fn second(at: i64) -> SessionTime {
    SessionTime::new(Nanos::new(at * 1_000_000_000))
}

fn volts(value: f64) -> MadeValueOwned {
    MadeValueOwned::Quantity(AnyQuantityOwned {
        prefix: Prefix::Unit,
        value: NumericValue::F64(value),
        unit: SIExprOwned::from(Volt::EXPR),
    })
}

fn word(text: &str) -> MadeValueOwned {
    MadeValueOwned::Text(MaxLen::new(text.to_owned()).expect("short"))
}

/// The app over a project with the states "mode" and "quiet" and the numbers "rail", its Inspector open and its playhead at
/// 2 s: idle and 1 V at 1 s, busy and 3.25 V at 2 s, nothing on "quiet".
fn bench() -> (TestSession, Window, Vec<TrackRef>) {
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(HourClock));
    let (served, cx) = (session.served(), CallContext::local());
    let named = |text: &str| MaxLen::new(text.to_owned()).expect("short");
    let track = |name: &str, kind, unit: &str| NewTrackOwned { name: named(name), kind, unit: named(unit), sampled: None };
    let tracks = vec![
        track("mode", TrackKind::State, ""),
        track("rail", TrackKind::Points, "V"),
        track("quiet", TrackKind::State, ""),
    ];
    let asked = NewTracksOwned { tape: None, tracks: MaxLen::new(tracks).expect("three") };
    let made = block_on(served.capture().create_tracks(&cx, asked)).expect("made").to_vec();
    let item = |at, value| MadeItemOwned { at: second(at), end: None, value };
    let items = [
        (made[0], vec![item(1, word("idle")), item(2, word("busy"))]),
        (made[1], vec![item(1, volts(1.0)), item(2, volts(3.25))]),
    ];
    for (track, items) in items {
        block_on(served.capture().append(&cx, track, MaxLen::new(items).expect("two"))).expect("they fit");
    }
    block_on(served.view().set_cursor(&cx, CursorId::Playhead, Some(second(2)))).expect("placed");
    let mut h = app_on(session.clone());
    open_inspector(&mut h);
    until(&mut h, "the values are read", |h| h.query_by_label(MODE).is_some());
    (session, h, made)
}

/// The whole label of the row of the track `name`, which has a value; its lane in the timeline has another one.
fn label_of(h: &Window, name: &str) -> String {
    let labels = h.query_all_by_label_contains(name).filter_map(|node| node.accesskit_node().label());
    labels.into_iter().find(|label| label.contains(", since 00:00:0")).unwrap_or_default()
}

#[test]
fn every_track_says_its_value_or_why_it_has_none() {
    let (session, mut h, _) = bench();
    h.get_by_label(QUIET);
    let label = label_of(&h, "rail, ");
    assert!(label.contains("3.25") && label.contains('V'), "{label}");

    let cx = CallContext::local();
    block_on(session.served().view().set_cursor(&cx, CursorId::Playhead, Some(second(1)))).expect("placed");
    until(&mut h, "it follows the playhead", |h| h.query_by_label("mode, idle, since 00:00:01.000").is_some());
}

#[test]
fn the_filter_leaves_the_tracks_with_its_words() {
    let (_session, mut h, _) = bench();
    h.get_by_label("Filter the tracks").click();
    h.step();
    h.get_by_label("Filter the tracks").type_text("QUI");
    until(&mut h, "the others are gone", |h| h.query_by_label(MODE).is_none());
    h.get_by_label(QUIET);
}

#[test]
fn a_click_selects_the_track_and_keeps_the_mark_the_difference_counts_from() {
    let (session, mut h, made) = bench();
    let (served, cx) = (session.served(), CallContext::local());
    let range = TimeRange { start: second(1), end: second(2) };
    let marked = SelectionOwned {
        items: MaxLen::default(),
        range: Some(range),
        tracks: MaxLen::default(),
    };
    block_on(served.view().select(&cx, marked)).expect("selected");
    let changed = format!("{MODE}, Δ changed");
    until(&mut h, "the difference to the mark", |h| h.query_by_label(&changed).is_some());
    let rail = label_of(&h, "rail, ");
    assert!(rail.contains("2.25"), "{rail}");

    h.get_by_label(&changed).click();
    let selected = |_: &Window| {
        let view = block_on(served.view().get(&cx)).expect("read");
        view.selection.tracks.to_vec() == [made[0]] && view.selection.range == Some(range)
    };
    until(&mut h, "the track is selected", selected);
}

fn button(h: &mut Window, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

#[test]
fn a_row_dragged_past_the_last_lane_shows_its_number_in_a_new_lane() {
    let (session, mut h, made) = bench();
    let label = label_of(&h, "rail, ");
    let from = h.get_by_label(&label).rect().center();
    let shown = || block_on(session.served().session().fields().list(&CallContext::local())).expect("read").lanes;
    h.hover_at(from);
    h.step();
    button(&mut h, from, true);
    // the timeline is left of the Inspector: down its middle until the room past the lanes takes the field
    let does = "Shows it in a new lane";
    let window = h.ctx.content_rect();
    let places = (1_u8..40).map(|n| Pos2::new(window.center().x, f32::from(n).mul_add(window.height() / 40.0, window.top())));
    let mut to = None;
    for at in places {
        h.hover_at(at);
        h.run_steps(2);
        if h.query_by_label(does).is_some() {
            to = Some(at);
            break;
        }
    }
    let to = to.expect("the timeline has room for a new lane");
    assert!(shown().is_empty(), "nothing before the drop");
    button(&mut h, to, false);
    until(&mut h, "a lane of its own", |_| shown().len() == 1);
    let lanes = shown();
    let first = lanes.first().and_then(|lane| lane.fields.first()).expect("one field");
    let rail = made[1].track;
    assert!(matches!(first, FieldRefOwned::Track { track, .. } if *track == rail), "{first:?}");
}
