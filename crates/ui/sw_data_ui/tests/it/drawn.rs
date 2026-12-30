//! What a person draws on the axis across of a plot (DATA-18): by the pointer, by the keyboard, by buttons and fields.
//!
//! The host here is as plain as a host may be: it keeps what the plot gives and gives it back each frame. It knows no
//! step, as nothing in the plot does.

use crate::tiles::{at, shown, table};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Shape, TouchPhase, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_dataset::{Column, Columns, Conditions, HeldTable, MemoryTable, Role as ColumnRole, Values};
use eventfull_dataset_view::{Across, CurveSpec, PlotSpec, Scale, Side, ValueRange};
use eventfull_table_api::{DrawnBand, DrawnBandsOwned, DrawnPlacesOwned, DrawnRegionsOwned, Region};
use sw_data_ui::{Drawn, DrawnOn, OpenTable, Picked, PlotView};
use ww_si::Count;

/// How far a value may lie from where the pointer put it: a point of the axis is worth about 0.01.
const NEAR: f64 = 0.04;

/// A plot and what its host keeps for it.
struct Bench {
    plot: PlotView,
    on: DrawnOn,
    /// How often the plot gave a new value.
    changes: usize,
}

type Window = Harness<'static, Bench>;

/// Ten rows: `current` in A over `supply` in V, both from 0 to 9.
fn line() -> OpenTable {
    let cells = || Values::Numbers((0..10).map(f64::from).collect());
    let heads = vec![
        Column::number("supply", "V").role(ColumnRole::Independent),
        Column::number("current", "A").role(ColumnRole::Measured),
    ];
    let held = HeldTable::new(Columns::new(heads).unwrap(), Conditions::default(), vec![cells(), cells()]).unwrap();
    table("line", MemoryTable::new(held))
}

/// A window with the plot of [line], on which `value` is drawn and at most `items_max` may be.
fn window(value: Drawn, items_max: u16) -> Window {
    let make = move |reader| Bench {
        plot: PlotView::new(reader, line()),
        on: DrawnOn { value, items_max: Count::new(items_max) },
        changes: 0,
    };
    shown(make, |bench, ui| {
        bench.plot.draw_on(Some(bench.on.clone()));
        bench.plot.ui(ui);
        if let Some(value) = bench.plot.drawn() {
            bench.on.value = value;
            bench.changes += 1;
        }
    })
}

fn regions(ends: &[(f64, f64)]) -> Drawn {
    let regions = ends.iter().map(|&(from, to)| Region { from, to }).collect();
    Drawn::Regions(DrawnRegionsOwned { unit: "V".to_owned(), regions })
}

fn places(places: &[f64]) -> Drawn {
    Drawn::Places(DrawnPlacesOwned { unit: "V".to_owned(), places: places.to_vec() })
}

fn band(place: f64, width: f64, height: Option<f64>) -> Drawn {
    let bands = vec![DrawnBand { place, width, height }];
    Drawn::Bands(DrawnBandsOwned { unit: "V".to_owned(), bands })
}

/// The ends of the regions that the host keeps.
fn ends(h: &Window) -> Vec<(f64, f64)> {
    match &h.state().on.value {
        Drawn::Regions(drawn) => drawn.regions.iter().map(|region| (region.from, region.to)).collect(),
        other => panic!("no regions: {other:?}"),
    }
}

/// The one band that the host keeps.
fn the_band(h: &Window) -> DrawnBand {
    match &h.state().on.value {
        Drawn::Bands(drawn) => *drawn.bands.first().expect("a band"),
        other => panic!("no bands: {other:?}"),
    }
}

#[track_caller]
fn near(found: f64, meant: f64) {
    assert!((found - meant).abs() < NEAR, "{found} is not about {meant}");
}

#[track_caller]
fn near_ends(h: &Window, meant: &[(f64, f64)]) {
    let found = ends(h);
    assert_eq!(found.len(), meant.len(), "{found:?}");
    for (found, meant) in found.iter().zip(meant) {
        near(found.0, meant.0);
        near(found.1, meant.1);
    }
}

fn area(h: &Window) -> Rect {
    crate::tiles::area(h, "line")
}

/// How many points of `area` one of a value takes, across and up: 0 to 9 with a twentieth of room at each side.
fn per_one(h: &Window) -> Vec2 {
    area(h).size() / 9.9
}

/// Where the values `across` and `up` lie.
fn spot(h: &Window, across: f32, up: f32) -> Pos2 {
    let (area, per) = (area(h), per_one(h));
    pos2(area.left() + (across + 0.45) * per.x, area.bottom() - (up + 0.45) * per.y)
}

/// A place on the handles, over the value `across`.
fn rail(h: &Window, across: f32) -> Pos2 {
    pos2(spot(h, across, 0.0).x, area(h).top() + 6.0)
}

/// The handle whose name begins with `name`; its numbers follow in it.
fn has_handle(h: &Window, name: &str) -> bool {
    h.query_all_by_label_contains(name).any(|node| node.accesskit_node().role() == Role::Unknown)
}

/// The middle of the handle whose name has `name`.
fn handle(h: &Window, name: &str) -> Pos2 {
    let found = h.get_all_by_label_contains(name).find(|node| node.accesskit_node().role() == Role::Unknown);
    found.unwrap_or_else(|| panic!("no handle {name}")).rect().center()
}

fn focus(h: &mut Window, name: &str) {
    let found = h.get_all_by_label_contains(name).find(|node| node.accesskit_node().role() == Role::Unknown);
    found.unwrap_or_else(|| panic!("no handle {name}")).focus();
    h.run_steps(3);
}

/// Whether the handle whose name has `name` has the keyboard.
fn is_focused(h: &Window, name: &str) -> bool {
    h.query_all_by_label_contains(name)
        .any(|node| node.accesskit_node().role() == Role::Unknown && node.is_focused())
}

fn mouse(h: &mut Window, at: Pos2, button: PointerButton, pressed: bool) {
    let modifiers = Modifiers::NONE;
    h.event(Event::PointerButton { pos: at, button, pressed, modifiers });
    h.step();
}

/// Presses at `from` and moves to `to` without letting go.
fn pull(h: &mut Window, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run_steps(2);
    mouse(h, from, PointerButton::Primary, true);
    h.hover_at(from.lerp(to, 0.5));
    h.hover_at(to);
    h.run_steps(2);
}

fn drag(h: &mut Window, from: Pos2, to: Pos2) {
    pull(h, from, to);
    mouse(h, to, PointerButton::Primary, false);
    h.run_steps(3);
}

fn click(h: &mut Window, at: Pos2, button: PointerButton) {
    h.hover_at(at);
    h.run_steps(2);
    mouse(h, at, button, true);
    mouse(h, at, button, false);
    h.run_steps(3);
}

/// Clicks the button or the line of a menu `label`; of two called the same the lower one, which is in the menu.
fn press(h: &mut Window, label: &str) {
    let nodes = h.get_all_by_role_and_label(Role::Button, label);
    let lowest = nodes.max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    lowest.expect("a button").click();
    h.run_steps(3);
}

fn key(h: &mut Window, key: Key, modifiers: Modifiers) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(3);
}

/// Types `text` into the field `label` and takes it with Enter.
fn fill(h: &mut Window, label: &str, text: &str) {
    h.get_by_role_and_label(Role::SpinButton, label).click();
    h.run_steps(3);
    h.event(Event::Text(text.to_owned()));
    h.run_steps(2);
    key(h, Key::Enter, Modifiers::NONE);
}

fn is_off(h: &Window, label: &str) -> bool {
    h.get_by_role_and_label(Role::Button, label).accesskit_node().is_disabled()
}

fn says(h: &Window, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// The range of the axis across, where it is zoomed or panned.
fn across(h: &Window) -> Option<ValueRange> {
    h.state().plot.spec().expect("a plot").bottom.range
}

#[test]
fn a_region_is_added_and_taken_out_with_the_buttons() {
    let mut h = window(regions(&[]), 8);
    assert!(is_off(&h, "Remove region"), "none is chosen");
    press(&mut h, "Add region");
    let [(from, to)] = ends(&h)[..] else {
        panic!("one region: {:?}", ends(&h));
    };
    near(f64::midpoint(from, to), 4.5);
    assert!(from < to);
    assert_eq!(h.state().on.value.unit(), "V");
    assert_eq!(h.state().changes, 1, "the new value comes once");
    press(&mut h, "Remove region");
    assert!(h.state().on.value.is_empty());
    assert!(is_off(&h, "Remove region"));
}

#[test]
fn a_new_region_does_not_lie_over_another() {
    let mut h = window(regions(&[(0.0, 6.0)]), 8);
    press(&mut h, "Add region");
    let all = ends(&h);
    assert!(all.iter().skip(1).all(|(from, _)| *from > 6.0), "{all:?}");
}

#[test]
fn a_handle_moves_a_region_and_the_drag_is_one_step() {
    let mut h = window(regions(&[(2.0, 4.0)]), 8);
    let (from, by) = (handle(&h, "Region 1: 2 V to 4 V"), per_one(&h).x * 3.0);
    pull(&mut h, from, from + vec2(by, 40.0));
    near_ends(&h, &[(5.0, 7.0)]);
    assert!(h.state().changes >= 2, "the value comes while it is dragged");
    mouse(&mut h, from + vec2(by, 40.0), PointerButton::Primary, false);
    h.run_steps(2);
    assert!(across(&h).is_none(), "the plot was not panned");
    press(&mut h, "Undo drawing");
    assert_eq!(ends(&h), [(2.0, 4.0)]);
    assert!(is_off(&h, "Undo drawing"));
    press(&mut h, "Redo drawing");
    near_ends(&h, &[(5.0, 7.0)]);
}

#[test]
fn either_edge_resizes_a_region_and_stops_at_the_other() {
    let mut h = window(regions(&[(2.0, 4.0)]), 8);
    let per = per_one(&h).x;
    let low = handle(&h, "Region 1, lower end");
    drag(&mut h, low, low - vec2(per, 0.0));
    near_ends(&h, &[(1.0, 4.0)]);
    let high = handle(&h, "Region 1, upper end");
    drag(&mut h, high, high + vec2(per * 2.0, 0.0));
    near_ends(&h, &[(1.0, 6.0)]);
    let low = handle(&h, "Region 1, lower end");
    drag(&mut h, low, low + vec2(per * 7.0, 0.0));
    let [(from, to)] = ends(&h)[..] else {
        panic!("one region");
    };
    assert_eq!(from, to, "an end does not pass the other");
}

#[test]
fn escape_gives_a_drag_back() {
    let mut h = window(regions(&[(2.0, 4.0)]), 8);
    let from = handle(&h, "Region 1: ");
    let to = from + vec2(120.0, 0.0);
    pull(&mut h, from, to);
    assert_ne!(ends(&h), [(2.0, 4.0)]);
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert_eq!(ends(&h), [(2.0, 4.0)]);
    h.hover_at(to + vec2(50.0, 0.0));
    h.run_steps(2);
    mouse(&mut h, to, PointerButton::Primary, false);
    h.run_steps(2);
    assert_eq!(ends(&h), [(2.0, 4.0)], "the rest of the drag moves nothing");
    assert!(is_off(&h, "Undo drawing"));
}

#[test]
fn below_the_handles_the_plot_keeps_its_gestures() {
    let mut h = window(regions(&[(0.0, 9.0)]), 8);
    let point = spot(&h, 5.0, 5.0);
    click(&mut h, point, PointerButton::Primary);
    let picked = Picked::of(&h.ctx, &at("data/line"));
    assert_eq!(picked.rows().len(), 1, "a click in a region picks the row");
    let (from, to) = (spot(&h, 5.0, 2.0), spot(&h, 4.0, 2.0));
    drag(&mut h, from, to);
    let range = across(&h).expect("a drag in a region pans the plot");
    near(range.lo, 0.55);
    assert_eq!(ends(&h), [(0.0, 9.0)]);
}

#[test]
fn the_wheel_zooms_over_a_handle_too() {
    let mut h = window(regions(&[(2.0, 7.0)]), 8);
    let on = handle(&h, "Region 1: ");
    h.hover_at(on);
    h.run_steps(2);
    h.event(Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 80.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::COMMAND,
    });
    h.run_steps(20);
    let range = across(&h).expect("the plot is zoomed");
    assert!(range.hi - range.lo < 9.0, "{range:?}");
    assert_eq!(ends(&h), [(2.0, 7.0)]);
}

#[test]
fn the_arrow_keys_move_a_handle_by_points() {
    let mut h = window(regions(&[(2.0, 4.0)]), 8);
    let one = 1.0 / f64::from(per_one(&h).x);
    focus(&mut h, "Region 1: ");
    key(&mut h, Key::ArrowRight, Modifiers::NONE);
    let after = ends(&h)[0];
    assert!((after.0 - 2.0 - one).abs() < one / 2.0, "{after:?} is a point on, {one}");
    key(&mut h, Key::ArrowLeft, Modifiers::SHIFT);
    let after = ends(&h)[0];
    assert!((after.0 - 2.0 + 9.0 * one).abs() < one, "{after:?} is nine points back");
    key(&mut h, Key::Z, Modifiers::COMMAND);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(ends(&h), [(2.0, 4.0)], "each press is a step");
    key(&mut h, Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    key(&mut h, Key::Y, Modifiers::COMMAND);
    assert_eq!(ends(&h)[0], after);
}

#[test]
fn a_key_chooses_its_own_handle_wherever_the_pointer_rests() {
    let mut h = window(regions(&[(1.0, 2.0), (4.0, 5.0)]), 8);
    let other = rail(&h, 4.5);
    h.hover_at(other);
    focus(&mut h, "Region 1: ");
    key(&mut h, Key::Space, Modifiers::NONE);
    assert!(is_focused(&h, "Region 1: "));
    assert_eq!(h.get_by_role_and_label(Role::SpinButton, "From of the region").value().as_deref(), Some("1 V"));
}

#[test]
fn a_held_arrow_key_is_one_step() {
    let mut h = window(places(&[3.0]), 8);
    focus(&mut h, "Place 1: ");
    for _ in 0..5 {
        h.key_down(Key::ArrowRight);
    }
    h.key_up(Key::ArrowRight);
    h.run_steps(3);
    assert_ne!(h.state().on.value, places(&[3.0]));
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(h.state().on.value, places(&[3.0]));
}

#[test]
fn delete_removes_and_the_keyboard_goes_on_to_the_next() {
    let mut h = window(regions(&[(1.0, 2.0), (4.0, 5.0)]), 8);
    focus(&mut h, "Region 1: ");
    key(&mut h, Key::Delete, Modifiers::NONE);
    assert_eq!(ends(&h), [(4.0, 5.0)]);
    assert!(is_focused(&h, "Region 1: 4 V to 5 V"));
    key(&mut h, Key::Delete, Modifiers::NONE);
    assert!(h.state().on.value.is_empty());
    key(&mut h, Key::Z, Modifiers::COMMAND);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(ends(&h), [(1.0, 2.0), (4.0, 5.0)], "the plot has the keyboard after the last one went");
}

#[test]
fn tab_goes_through_the_handles_in_order() {
    let mut h = window(regions(&[(1.0, 2.0), (4.0, 5.0)]), 8);
    focus(&mut h, "Region 1: ");
    for name in ["Region 1, lower end", "Region 1, upper end", "Region 2: ", "Region 2, lower end"] {
        key(&mut h, Key::Tab, Modifiers::NONE);
        assert!(is_focused(&h, name), "Tab goes to {name}");
    }
}

#[test]
fn a_field_takes_the_exact_number_and_keeps_the_ends_in_order() {
    let mut h = window(regions(&[(2.0, 4.0)]), 8);
    let on = handle(&h, "Region 1: ");
    click(&mut h, on, PointerButton::Primary);
    fill(&mut h, "From of the region", "3.25671");
    assert_eq!(ends(&h), [(3.25671, 4.0)]);
    fill(&mut h, "To of the region", "1");
    assert_eq!(ends(&h), [(3.25671, 3.25671)], "an end does not pass the other");
    fill(&mut h, "To of the region", "nonsense");
    assert_eq!(ends(&h), [(3.25671, 3.25671)]);
    press(&mut h, "Undo drawing");
    press(&mut h, "Undo drawing");
    assert_eq!(ends(&h), [(2.0, 4.0)]);
}

#[test]
fn a_field_has_the_unit_of_the_axis_and_is_off_while_none_is_chosen() {
    let mut h = window(regions(&[(2.0, 4.0)]), 8);
    assert!(h.get_by_role_and_label(Role::SpinButton, "From of the region").accesskit_node().is_disabled());
    focus(&mut h, "Region 1: ");
    let field = h.get_by_role_and_label(Role::SpinButton, "From of the region");
    assert!(!field.accesskit_node().is_disabled());
    assert_eq!(field.value().as_deref(), Some("2 V"));
}

#[test]
fn a_band_is_widened_about_its_middle_and_given_a_height() {
    let mut h = window(band(4.0, 1.0, None), 8);
    let per = per_one(&h).x;
    let edge = handle(&h, "Band 1, upper edge");
    drag(&mut h, edge, edge + vec2(per, 0.0));
    let wide = the_band(&h);
    assert_eq!((wide.place, wide.height), (4.0, None));
    near(wide.width, 3.0);
    assert!(says(&h, "height found by itself"), "the name of the band says it");
    assert!(!has_handle(&h, "Band 1, height"));

    h.get_by_role_and_label(Role::CheckBox, "Height found by itself").click();
    h.run_steps(3);
    near(the_band(&h).height.expect("a height"), 4.5);
    let top = handle(&h, "Band 1, height");
    let up = vec2(0.0, -per_one(&h).y * 2.0);
    drag(&mut h, top, top + up);
    near(the_band(&h).height.expect("a height"), 6.5);
    fill(&mut h, "Height of the band", "7.25");
    assert_eq!(the_band(&h).height, Some(7.25));

    h.get_by_role_and_label(Role::CheckBox, "Height found by itself").click();
    h.run_steps(3);
    assert_eq!(the_band(&h).height, None);
}

#[test]
fn the_width_of_a_band_stays_above_nothing() {
    let mut h = window(band(4.0, 2.0, None), 8);
    let edge = handle(&h, "Band 1, upper edge");
    let far = vec2(per_one(&h).x * 3.0, 0.0);
    drag(&mut h, edge, edge - far);
    assert!(the_band(&h).width > 0.0);
    let before = the_band(&h);
    fill(&mut h, "Width of the band", "-3");
    assert_eq!(the_band(&h), before, "no band is that wide");
}

#[test]
fn a_place_is_added_and_moved() {
    let mut h = window(places(&[]), 8);
    press(&mut h, "Add place");
    let from = handle(&h, "Place 1: ");
    let to = from + vec2(per_one(&h).x * 2.0, 0.0);
    drag(&mut h, from, to);
    let Drawn::Places(drawn) = &h.state().on.value else {
        panic!("places");
    };
    near(drawn.places[0], 6.5);
}

#[test]
fn no_more_than_allowed_go_in_and_the_button_says_why() {
    let mut h = window(regions(&[(2.0, 4.0)]), 1);
    assert!(is_off(&h, "Add region"));
    let button = h.get_by_role_and_label(Role::Button, "Add region").rect().center();
    h.hover_at(button);
    h.run_steps(20);
    assert!(says(&h, "1 is the most that may be drawn"));
    h.state_mut().on.items_max = Count::new(2);
    h.run_steps(2);
    press(&mut h, "Add region");
    assert_eq!(ends(&h).len(), 2);
}

#[test]
fn clicks_choose_what_lies_over_each_other_one_after_the_other() {
    let mut h = window(regions(&[(1.0, 8.0), (3.0, 6.0), (4.0, 5.0)]), 8);
    for from in ["4 V", "3 V", "1 V", "4 V"] {
        let on = rail(&h, 4.5);
        click(&mut h, on, PointerButton::Primary);
        assert_eq!(h.get_by_role_and_label(Role::SpinButton, "From of the region").value().as_deref(), Some(from));
    }
    let on = rail(&h, 4.5);
    click(&mut h, on, PointerButton::Primary);
    let one = per_one(&h).x;
    drag(&mut h, on, on + vec2(one, 0.0));
    near_ends(&h, &[(1.0, 8.0), (4.0, 7.0), (4.0, 5.0)]);
}

#[test]
fn the_menu_adds_where_it_was_opened_and_removes_the_one_it_was_opened_on() {
    let mut h = window(regions(&[]), 8);
    let at = spot(&h, 7.0, 3.0);
    click(&mut h, at, PointerButton::Secondary);
    press(&mut h, "Add a region here");
    let [(from, to)] = ends(&h)[..] else {
        panic!("one region: {:?}", ends(&h));
    };
    near(f64::midpoint(from, to), 7.0);
    let on = handle(&h, "Region 1: ");
    click(&mut h, on, PointerButton::Secondary);
    press(&mut h, "Remove region");
    assert!(h.state().on.value.is_empty());
}

#[test]
fn what_was_drawn_on_an_axis_of_another_unit_is_not_drawn_here() {
    let mut h = window(
        Drawn::Regions(DrawnRegionsOwned {
            unit: "mV".to_owned(),
            regions: vec![Region { from: 2.0, to: 4.0 }],
        }),
        8,
    );
    assert!(says(&h, "were drawn on an axis in mV, and this one is in V"));
    assert!(says(&h, "Numbers are not converted"));
    assert!(!has_handle(&h, "Region 1"));
    assert!(is_off(&h, "Add region"));
    press(&mut h, "Remove all");
    assert!(h.state().on.value.is_empty());
    press(&mut h, "Add region");
    assert_eq!(h.state().on.value.unit(), "V");
}

#[test]
fn a_log_axis_keeps_the_ratio_of_a_region() {
    let mut h = window(regions(&[(1.0, 2.0)]), 8);
    let mut spec = h.state().plot.spec().expect("a plot").clone();
    spec.bottom.scale = Scale::Log;
    h.state_mut().plot.set_spec(spec);
    h.run_steps(4);
    let grip = |h: &Window| handle(h, "Region 1: ");
    let edges = |h: &Window| handle(h, "Region 1, upper end").x - handle(h, "Region 1, lower end").x;
    let (from, wide) = (grip(&h), edges(&h));
    drag(&mut h, from, from + vec2(wide, 0.0));
    let [(low, high)] = ends(&h)[..] else {
        panic!("one region");
    };
    assert!(low > 1.5, "{low} has moved");
    assert!((high / low - 2.0).abs() < 0.03, "{low} to {high} is still an octave");
}

#[test]
fn one_outside_the_shown_span_is_reached_by_the_list() {
    let mut h = window(regions(&[(2.0, 4.0), (100.0, 110.0)]), 8);
    assert!(!has_handle(&h, "Region 2"));
    press(&mut h, "Regions: 2 of 8");
    press(&mut h, "Region 2: 100 V to 110 V (outside)");
    assert!(is_focused(&h, "Region 2: 100 V to 110 V"));
    key(&mut h, Key::ArrowLeft, Modifiers::SHIFT);
    let moved = ends(&h)[1];
    assert!(moved.0 < 100.0 && moved.0 > 99.0, "{moved:?}");
    near(moved.1 - moved.0, 10.0);
}

#[test]
fn a_shade_shows_where_a_region_lies() {
    let h = window(regions(&[(2.0, 4.0)]), 8);
    let (left, right, high) = (spot(&h, 2.0, 0.0).x, spot(&h, 4.0, 0.0).x, area(&h).height());
    let is_shade = |shape: &Shape| {
        let Shape::Rect(shape) = shape else {
            return false;
        };
        let ends = (shape.rect.left() - left).abs() < 1.0 && (shape.rect.right() - right).abs() < 1.0;
        ends && (shape.rect.height() - high).abs() < 1.0
    };
    assert!(crate::tiles::shapes(&h).iter().any(is_shade));
}

#[test]
fn the_undo_of_the_drawing_leaves_the_keys_of_others_alone() {
    let mut h = window(regions(&[(2.0, 4.0)]), 8);
    let from = handle(&h, "Region 1: ");
    drag(&mut h, from, from + vec2(100.0, 0.0));
    let after = ends(&h);
    h.ctx
        .memory_mut(|memory| memory.surrender_focus(memory.focused().expect("the handle has the keyboard")));
    h.run_steps(2);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(ends(&h), after, "without the keyboard the plot takes no undo");
    let empty = spot(&h, 1.0, 8.0);
    click(&mut h, empty, PointerButton::Primary);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(ends(&h), [(2.0, 4.0)], "a click in the plot gives it the keyboard");
}

#[test]
fn without_a_drawing_the_plot_is_as_it_was() {
    let make = |reader| PlotView::new(reader, line());
    let mut h = shown(make, |plot: &mut PlotView, ui| {
        plot.draw_on(None);
        plot.ui(ui);
    });
    h.run_steps(2);
    assert!(h.query_by_label("Undo drawing").is_none());
    assert!(h.query_by_label_contains("handles at the upper edge").is_none());
    assert_eq!(h.state_mut().drawn(), None);
}

#[test]
fn drawn_regions_look_as_kept() {
    let mut h = window(regions(&[(1.0, 3.0), (5.0, 7.5)]), 8);
    let on = rail(&h, 2.0);
    click(&mut h, on, PointerButton::Primary);
    h.snapshot_options("data_drawn_regions", &sw_ui_testkit::snapshot_options());
}

/// The table of [line] with `count` curves more, as a step finds one for each band.
fn found(count: usize) -> OpenTable {
    let mut heads = vec![Column::number("supply", "V").role(ColumnRole::Independent)];
    heads.extend((0..=count).map(|at| Column::number(&named(at), "A").role(ColumnRole::Measured)));
    let cells = (0..heads.len()).map(|_| Values::Numbers((0..10).map(f64::from).collect())).collect();
    let held = HeldTable::new(Columns::new(heads).unwrap(), Conditions::default(), cells).unwrap();
    table("line", MemoryTable::new(held))
}

/// The curve at `at` of [found]: three or four of them fill a line of the window.
fn named(at: usize) -> String {
    format!("the curve of the band number {at}")
}

/// Puts [found] and all its curves into the plot, as the view of a step does with a new result.
fn give_found(h: &mut Window, count: usize) {
    let curves = (0..=count).map(|at| CurveSpec {
        column: named(at),
        side: Side::Left,
        drawn: eventfull_dataset_view::Drawn::Line,
    });
    let spec = PlotSpec {
        across: Across::Column("supply".to_owned()),
        curves: curves.collect(),
        ..PlotSpec::default()
    };
    let plot = &mut h.state_mut().plot;
    plot.set_table(found(count));
    plot.set_spec(spec);
}

/// Where the names of the curves stand, the first and the last of [found].
fn names(h: &Window, count: usize) -> [Rect; 2] {
    [0, count].map(|at| h.get_by_role_and_label(Role::Button, &named(at)).rect())
}

#[test]
fn a_curve_that_is_added_moves_nothing_a_person_draws_with() {
    let mut h = window(band(4.0, 1.0, None), 8);
    give_found(&mut h, 1);
    h.run_steps(4);
    let on = handle(&h, "Band 1: ");
    click(&mut h, on, PointerButton::Primary);
    let places = |h: &Window| {
        let button = |label| h.get_by_role_and_label(Role::Button, label).rect();
        let field = |label| h.get_by_role_and_label(Role::SpinButton, label).rect();
        [
            button("Add band"),
            button("Remove all"),
            field("Middle of the band"),
            field("Width of the band"),
        ]
    };
    let before = places(&h);
    assert!(names(&h, 1)[0].top() > before[3].bottom(), "the names stand below the fields");
    give_found(&mut h, 6);
    h.run_steps(4);
    let [first, last] = names(&h, 6);
    assert!(last.top() > first.bottom(), "the names take another line");
    assert_eq!(places(&h), before);
}

#[test]
fn a_curve_that_comes_during_a_drag_moves_the_plot_only_once_it_is_let_go() {
    let mut h = window(regions(&[(2.0, 4.0)]), 8);
    give_found(&mut h, 1);
    h.run_steps(4);
    let before = area(&h);
    let (from, by) = (handle(&h, "Region 1: "), per_one(&h).x * 3.0);
    let to = from + vec2(by, 0.0);
    pull(&mut h, from, to);
    give_found(&mut h, 6);
    h.run_steps(4);
    let during = area(&h);
    assert_eq!((during.top(), during.bottom()), (before.top(), before.bottom()));
    mouse(&mut h, to, PointerButton::Primary, false);
    near_ends(&h, &[(5.0, 7.0)]);
    h.run_steps(4);
    let [first, last] = names(&h, 6);
    assert!(last.top() > first.bottom() && area(&h).top() > last.bottom(), "then the names get their room");
    near_ends(&h, &[(5.0, 7.0)]);
}
