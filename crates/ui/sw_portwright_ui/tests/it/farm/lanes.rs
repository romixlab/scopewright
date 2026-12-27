//! The current of each dongle as a small lane in its tile (TL-379): what it says, whose click it is, and what is saved.

use super::rack::{Rack, View, WINDOW, Window, click, on, role, top, word};
use super::tiles::{TooOld, opens};
use egui::accesskit::Role;
use egui::{Pos2, vec2};
use egui_kittest::Node;
use egui_kittest::kittest::{By, NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use portwright_api::Ampere;
use std::sync::Arc;
use sw_api::sw_api_types::{RoleOwned, SessionTime, SourceRefOwned};
use sw_api::sw_capture_api::{RecordOntoOwned, RecordSpecOwned};
use sw_panel_testkit::shows;
use sw_portwright_ui::farm::FarmWidget;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// Longer than a lane reaches back.
const PAST_THE_LANE: Millis<u32> = Millis::new(9_000);

/// The lane in the tile of the dongle of `index`: it has the dongle's role as its name, as the tile has.
fn lane<'h>(h: &'h View<'_>, index: usize) -> Option<Node<'h>> {
    let name = role(index);
    let mut named =
        h.query_all(By::new().predicate(move |node| node.label().as_deref() == Some(name.as_str()) && node.role() == Role::Unknown));
    named.next()
}

/// What that lane says: the newest value, then the lowest and highest, or why there is none.
fn said(h: &View<'_>, index: usize) -> String {
    let lane = lane(h, index).expect("the tile has a lane");
    lane.accesskit_node().value().unwrap_or_default()
}

/// Whether that lane shows values: it says its lowest and highest, or the one both are, after the newest.
fn has_values(h: &View<'_>, index: usize) -> bool {
    said(h, index).split_once(", ").is_some_and(|(_, extremes)| extremes.ends_with('A'))
}

/// A rack of dongles whose devices take `currents`, in milliamperes.
fn taking(currents: &[i32]) -> Rack {
    let mut rack = Rack::empty();
    for current in currents {
        rack.add(on(Ampere::milli(*current)));
    }
    rack
}

/// The farm on `rack`, each lane reaching over values from its left edge on.
fn filled(rack: &Rack) -> Window {
    let mut h = rack.live();
    let all = |h: &View<'_>| (0..rack.mocks.len()).all(|index| has_values(h, index));
    rack.until(&mut h, "every lane", all);
    rack.walk(&mut h, PAST_THE_LANE);
    h.run_steps(2);
    rack.until(&mut h, "every lane, later", all);
    h
}

/// A point of the lane of the dongle of `index` at its left end, seconds back and beside the buttons of the lane.
fn early(h: &View<'_>, index: usize) -> Pos2 {
    let rect = lane(h, index).expect("the tile has a lane").rect();
    rect.left_center() + vec2(5.0, 0.0)
}

/// The rows of the graph's line at the left end of the lane of the dongle of `index`, from the lane's top, once all it shows
/// is `current`, in milliamperes. The dashes of zero are no line: they move with the time.
fn graph_of(rack: &Rack, h: &mut Window, (index, current): (usize, i32)) -> Vec<u32> {
    rack.mocks[index].with(move |state| state.reading.current = Ampere::milli(current));
    rack.walk(h, PAST_THE_LANE);
    let digits = current.to_string();
    rack.until(h, "that current alone", |h| {
        let said = said(h, index);
        said.split_once(", ")
            .is_some_and(|(_, extremes)| extremes.starts_with(&digits) && !extremes.contains(" to "))
    });
    let rect = lane(h, index).expect("the tile has a lane").rect();
    let image = h.render().expect("the window renders");
    // beside the numbers, whose room changes with them
    let (left, top) = (rect.left() as u32 + 1, rect.top() as u32);
    let ground = image.get_pixel(left, top).0;
    let is_line = |row: &u32| (left..left + 10).all(|x| image.get_pixel(x, top + row).0 != ground);
    (0..rect.height() as u32).filter(is_line).collect()
}

/// A click of the pointer at `at`.
fn tap(h: &mut Window, at: Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.drop_at(at);
    h.step();
}

/// Where the playhead of the session stands.
fn playhead(rack: &Rack) -> Option<SessionTime> {
    let api = rack.commands.caller();
    block_on(api.view().get(&api.cx())).expect("the view reads").cursors.playhead
}

/// Records the meter of the dongle of `index` from now on.
fn record(rack: &Rack, index: usize) {
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new(role(index)).expect("a short role")),
        path: MaxLen::new("meter.reading".to_owned()).expect("a short path"),
    };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source]).expect("one source")),
        onto: RecordOntoOwned::Gathering,
    };
    let api = rack.commands.caller();
    block_on(api.capture().record(&api.cx(), spec)).expect("the meter records");
}

#[test]
fn a_large_tile_draws_the_current_of_its_own_dongle_and_a_small_one_has_no_lane() {
    let rack = taking(&[100, 300]);
    let mut h = filled(&rack);
    assert!(said(&h, 0).contains("100") && !said(&h, 0).contains("300"), "{}", said(&h, 0));
    assert!(said(&h, 1).contains("300") && !said(&h, 1).contains("100"), "{}", said(&h, 1));
    let tile = h.get_by_role_and_label(Role::CheckBox, "pw0").rect();
    let place = lane(&h, 0).expect("the tile has a lane").rect();
    assert!(tile.contains_rect(place), "{place:?} in {tile:?}");
    assert_eq!(place.height(), 30.0);
    click(&mut h, "small");
    h.run_steps(2);
    assert!(lane(&h, 0).is_none() && lane(&h, 1).is_none());
}

#[test]
fn the_lowest_and_highest_value_are_of_the_values_shown() {
    let rack = taking(&[100]);
    let mut h = filled(&rack);
    rack.mocks[0].with(|state| state.reading.current = Ampere::milli(200));
    rack.until(&mut h, "both values", |h| said(h, 0).contains("100 to 200 mA"));
    rack.walk(&mut h, PAST_THE_LANE);
    rack.until(&mut h, "the first value to leave", |h| said(h, 0).ends_with(", 200 mA"));
}

#[test]
fn the_noise_of_an_idle_device_stays_low_in_its_lane() {
    let rack = taking(&[100]);
    let mut h = filled(&rack);
    let [one, five, twenty, most] = [1, 5, 20, 200].map(|current| graph_of(&rack, &mut h, (0, current)));
    // a steady current above the least reach of the lane fills it, whatever its size
    assert!(!most.is_empty(), "the line is found");
    assert_eq!(twenty, most, "20 mA and 200 mA reach the top");
    assert!(one > five, "1 mA stands lower than 5 mA: {one:?} and {five:?}");
    assert!(five > twenty, "5 mA does not reach the top: {five:?} and {twenty:?}");
}

#[test]
fn a_dongle_that_left_keeps_its_last_values_until_they_leave_the_lane() {
    let rack = taking(&[100, 300]);
    let mut h = filled(&rack);
    rack.unplug(0);
    rack.until(&mut h, "the loss", |h| word(h, "pw0").starts_with("gone"));
    assert!(has_values(&h, 0), "{}", said(&h, 0));
    rack.walk(&mut h, PAST_THE_LANE);
    rack.until(&mut h, "its values to leave", |h| !has_values(h, 0));
    assert!(has_values(&h, 1), "the other goes on");
}

#[test]
fn a_dongle_too_old_to_talk_to_says_so_in_place_of_its_lane() {
    let rack = Rack::empty();
    let old = rack.hub.plug("portwright", "B001", Arc::new(TooOld));
    rack.name(&old, &role(0));
    let mut h = rack.open(WINDOW);
    rack.until(&mut h, "the old one", |h| word(h, "pw0") == "old");
    assert_eq!(said(&h, 0), "This firmware is too old for this app and answers none of its requests.");
}

#[test]
fn a_click_on_the_lane_shows_the_moment_and_does_not_pick_the_tile() {
    let rack = taking(&[100]);
    record(&rack, 0);
    let mut h = filled(&rack);
    let before = playhead(&rack);
    let at = early(&h, 0);
    tap(&mut h, at);
    rack.until(&mut h, "the moment", |_| playhead(&rack) != before);
    let shown = playhead(&rack).expect("a moment is shown");
    assert!(shown < rack.commands.now(), "a moment of the past");
    assert!(!shows(&h, "1 picked"));
}

#[test]
fn a_click_on_a_lane_that_is_not_recorded_changes_nothing() {
    let rack = taking(&[100]);
    let mut h = filled(&rack);
    let before = playhead(&rack);
    let at = early(&h, 0);
    tap(&mut h, at);
    h.run_steps(3);
    assert_eq!(playhead(&rack), before);
    assert!(!shows(&h, "1 picked"));
    let beside = top(&h, "pw0");
    tap(&mut h, beside);
    assert!(shows(&h, "1 picked"), "the rest of the tile picks it");
}

#[test]
fn a_double_click_on_the_lane_opens_the_power_panel() {
    let rack = taking(&[100]);
    let mut h = filled(&rack);
    let at = early(&h, 0);
    tap(&mut h, at);
    tap(&mut h, at);
    opens(&rack, &mut h, "portwright-power");
    assert!(!shows(&h, "1 picked"));
}

#[test]
fn each_lane_keeps_its_own_look_with_the_layout() {
    let rack = taking(&[100, 300]);
    let mut h = filled(&rack);
    let saved = |h: &View<'_>| serde_json::to_string(&h.state().widget).expect("it is saved");
    assert!(!saved(&h).contains("lanes"), "nobody changed one: {}", saved(&h));
    lane(&h, 1).expect("the tile has a lane").click_secondary();
    h.run_steps(2);
    click(&mut h, "Fitted to the values");
    h.run_steps(2);
    let text = saved(&h);
    assert!(text.contains(r#""lanes":{"pw1":{"span_ms":8000,"fitted":true}}"#), "{text}");
    let loaded: FarmWidget = serde_json::from_str(&text).expect("it is read");
    assert_eq!(serde_json::to_string(&loaded).expect("it is saved again"), text);
}

#[test]
fn only_the_tiles_in_view_have_a_lane() {
    let rack = Rack::of(20);
    // the first two rows of six
    let mut h = rack.open(vec2(WINDOW.x, 330.0));
    rack.until(&mut h, "every dongle", |h| shows(h, "20 live"));
    let lanes = (0..20).filter(|index| lane(&h, *index).is_some()).count();
    assert_eq!(lanes, 12);
}
