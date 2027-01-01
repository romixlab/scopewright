//! The map tile.

use crate::tiles::{at, ink, inked, palette, shapes, shown};
use egui::accesskit::Role;
use egui::epaint::Shape;
use egui::{Color32, Key, Pos2, Rect, Theme, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_dataset::{Axis, Conditions, MemoryGrid, PlaceIndex, Quantity, Unit};
use eventfull_dataset_view::{HeldPlace, MapSpec, Scale, Shown, ValueRange};
use eventfull_view::heatmap::ColourMap;
use std::sync::Arc;
use sw_plot_ui::{MapView, OpenGrid, Picked};
use ww_si::Index;

/// Frames enough for a read, for a menu and for a click that waits for a second one.
const SETTLED: usize = 8;

type Tile = Harness<'static, MapView>;

fn tile(grid: MemoryGrid) -> Tile {
    let grid = OpenGrid::new(at("data/efficiency"), Arc::new(grid));
    let mut h = shown(|reader| MapView::new(reader, grid), |view, ui| view.ui(ui));
    h.run_steps(SETTLED);
    h
}

/// A grid of `level` in V over `axes`, whose cell at each place counted from 0 is what `cell` says.
fn level(axes: Vec<Axis>, cell: impl Fn(u32) -> f64) -> MemoryGrid {
    let count: u32 = axes.iter().map(Axis::count).product();
    let quantity = Quantity { name: "level".into(), unit: Unit::from("V") };
    MemoryGrid::new(axes, quantity, Conditions::default(), (0..count).map(cell).collect()).expect("a cell each")
}

fn even(name: &str, first: f64, count: u32) -> Axis {
    Axis::regular(name, "", first, 1.0, count).expect("an even axis")
}

/// Where the cells lie: between the axes.
fn area(h: &Tile) -> Rect {
    h.get_by_label("Cells").rect()
}

/// The place at the shares `across` from the left and `up` from the foot of the map.
fn on_map(h: &Tile, across: f32, up: f32) -> Pos2 {
    let area = area(h);
    pos2(area.left() + across * area.width(), area.bottom() - up * area.height())
}

fn point(h: &mut Tile, at: Pos2) {
    h.hover_at(at);
    h.run_steps(2);
}

/// Presses and lets go at `at`.
fn click(h: &Tile, at: Pos2) {
    h.hover_at(at);
    h.drag_at(at);
    h.drop_at(at);
}

/// Turns the wheel at `at` by `by` with the timeline's zoom key.
fn wheel(h: &mut Tile, at: Pos2, by: f32) {
    turn(h, at, by, egui::Modifiers::COMMAND);
}

fn turn(h: &mut Tile, at: Pos2, by: f32, modifiers: egui::Modifiers) {
    h.hover_at(at);
    h.event(egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, by),
        modifiers,
        phase: egui::TouchPhase::Move,
    });
    h.run_steps(SETTLED);
}

/// Opens the menu `name` and clicks `entry`.
fn choose(h: &mut Tile, name: &str, entry: &str) {
    h.get_by_label(name).click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, entry).click();
    h.run_steps(SETTLED);
}

/// Opens the menu `name` at the bar of colours and clicks `entry`.
fn choose_colours(h: &mut Tile, name: &str, entry: &str) {
    h.get_by_label("Colour bar").click();
    h.run_steps(4);
    choose(h, name, entry);
}

fn spec(h: &Tile) -> &MapSpec {
    h.state().spec().expect("a map")
}

fn has(h: &Tile, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// The colours of the foot and of the head of the scale, as the window shows them.
fn scale_ends(h: &mut Tile) -> [Color32; 2] {
    let scale = h.get_by_label_contains("Colours: ").rect().shrink(1.5);
    let per_point = h.ctx.pixels_per_point();
    let picture = h.render().expect("a picture");
    [scale.center_bottom(), scale.center_top()].map(|at| {
        let [red, green, blue, _] = picture.get_pixel((at.x * per_point) as u32, (at.y * per_point) as u32).0;
        Color32::from_rgb(red, green, blue)
    })
}

/// Whether the scale is drawn in `map`, from its least colour to its greatest.
fn is_scale_of(h: &mut Tile, map: ColourMap) -> bool {
    let want = [0.0, 1.0].map(|share| ink(map.colour(share).expect("a colour")));
    let near = |a: Color32, b: Color32| a.to_array().iter().zip(b.to_array()).all(|(a, b)| a.abs_diff(b) < 12);
    scale_ends(h).into_iter().zip(want).all(|(is, want)| near(is, want))
}

#[test]
fn a_grid_is_a_map_with_its_scale_and_its_missing_cells_counted() {
    let mut h = tile(MemoryGrid::efficiency());
    h.get_by_label("Map of efficiency");
    h.get_by_label("1 of 312 cells is missing (hatched).");
    let ends = h.get_by_label_contains("Colours: ");
    assert!(ends.rect().left() > area(&h).right(), "the scale is beside the map");
    assert!(has(&h, " to ") && has(&h, " %"), "with both ends and the unit");
    let window = h.ctx.content_rect();
    for part in ["Across", "Up", "Colour bar", "Contour lines", "Cut along", "Cut", "Fit all"] {
        assert!(window.contains_rect(h.get_by_label(part).rect()), "{part} is on the screen");
    }
    assert!(window.contains_rect(ends.rect()) && window.contains_rect(area(&h)));
    h.snapshot_options("data_map", &sw_ui_testkit::snapshot_options());
}

#[test]
fn the_cell_under_the_pointer_is_read_with_both_places() {
    let mut h = tile(MemoryGrid::efficiency());
    let foot = on_map(&h, 0.01, 0.02);
    point(&mut h, foot);
    let label = h.get_by_label_contains(" % at load current 0.05 A, input voltage 8 V");
    assert!(label.rect().top() >= area(&h).bottom());
    let head = on_map(&h, 0.99, 0.98);
    point(&mut h, head);
    h.get_by_label("Missing at load current 3 A, input voltage 20 V");
    let away = pos2(1.0, 1.0);
    point(&mut h, away);
    assert!(!has(&h, "Missing at"), "nothing is said of a cell the pointer left");
}

#[test]
fn a_block_of_cells_says_its_least_and_its_greatest() {
    let mut h = tile(level(vec![even("row", 0.0, 2), even("column", 0.0, 9_000)], f64::from));
    let middle = on_map(&h, 0.5, 0.25);
    point(&mut h, middle);
    let label = h.get_by_label_contains(" cells at column ");
    let text = label.accesskit_node().label().or_else(|| label.value()).expect("a text");
    let (ends, places) = text.split_once(" V in ").expect("the ends with their unit, then how many cells");
    let (least, greatest) = ends.split_once(" to ").expect("two ends");
    assert!(least.parse::<f64>().expect("a number") < greatest.parse().expect("a number"), "{text}");
    assert!(places.contains(", row 0"), "{text}");
    choose_colours(&mut h, "Block colour", "least");
    assert_eq!(spec(&h).block, eventfull_dataset_view::BlockShown::Least);
}

#[test]
fn the_shapes_do_not_grow_with_the_cells() {
    let shapes = |side: u32| {
        let h = tile(level(vec![even("row", 0.0, side), even("column", 0.0, side)], f64::from));
        shapes(&h).len()
    };
    let (few, many) = (shapes(10), shapes(300));
    assert!(many < few + 100, "{few} shapes for 100 cells, {many} for 90 000");
}

#[test]
fn a_log_scale_spreads_the_places_by_their_ratio() {
    let mut h = tile(MemoryGrid::efficiency());
    let fifth = on_map(&h, 0.2, 0.02);
    point(&mut h, fifth);
    assert!(!has(&h, "at load current 0.05 A"), "a fifth of the way is far above 0.05 A on a linear scale");
    choose(&mut h, "Across", "Log");
    assert_eq!(spec(&h).across_scale, Scale::Log);
    let fifth = on_map(&h, 0.2, 0.02);
    point(&mut h, fifth);
    h.get_by_label_contains("at load current 0.05 A, input voltage 8 V");
}

#[test]
fn a_log_scale_is_off_for_an_axis_with_a_place_at_0() {
    let mut h = tile(level(vec![even("row", 1.0, 4), even("column", 0.0, 4)], f64::from));
    choose(&mut h, "Across", "Log");
    assert_eq!(spec(&h).across_scale, Scale::Linear);
    h.key_press(Key::Escape);
    h.run_steps(4);
    choose(&mut h, "Up", "Log");
    assert_eq!(spec(&h).up_scale, Scale::Log);
}

#[test]
fn outliers_are_left_out_of_the_colours_when_asked() {
    let cell = |at: u32| if at == 99 { 1e6 } else { f64::from(at + 1) };
    let mut h = tile(level(vec![even("row", 0.0, 10), even("column", 0.0, 10)], cell));
    h.get_by_label("Colours: 1 to 1000000 V");
    choose_colours(&mut h, "Colour range", "without outliers");
    h.get_by_label("Colours: 2.98 to 98.02 V");
    choose_colours(&mut h, "Colour range", "all values");
    h.get_by_label("Colours: 1 to 1000000 V");
}

#[test]
fn the_colours_go_with_the_theme_until_one_is_chosen() {
    let mut h = tile(MemoryGrid::efficiency());
    h.ctx.set_theme(Theme::Dark);
    h.run_steps(SETTLED);
    assert!(is_scale_of(&mut h, ColourMap::Magma));
    h.ctx.set_theme(Theme::Light);
    h.run_steps(SETTLED);
    assert!(is_scale_of(&mut h, ColourMap::RedPurple));
    choose_colours(&mut h, "Colours", "cividis");
    h.get_by_label("Colour bar").click();
    h.run_steps(4);
    assert_eq!(h.get_by_label("Colours").value().as_deref(), Some("cividis"));
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(is_scale_of(&mut h, ColourMap::Cividis));
}

/// `temperature` at 25, 60 and 85 °C, `row` and `column`; a cell counts up from 0.
fn three_axes() -> MemoryGrid {
    let temperature = Axis::listed("temperature", "°C", &[25.0, 60.0, 85.0]).expect("a rising axis");
    level(vec![temperature, even("row", 0.0, 2), even("column", 0.0, 2)], f64::from)
}

#[test]
fn an_axis_that_is_not_drawn_has_a_slider_with_its_value() {
    let mut h = tile(three_axes());
    h.get_by_label("25 °C");
    let foot = on_map(&h, 0.1, 0.1);
    point(&mut h, foot);
    h.get_by_label("0 V at column 0, row 0");
    h.get_by_label("temperature").focus();
    h.key_press(Key::ArrowRight);
    h.run_steps(SETTLED);
    h.get_by_label("60 °C");
    let held = HeldPlace { axis: "temperature".into(), place: PlaceIndex::new(1) };
    assert_eq!(spec(&h).at, [held]);
    let foot = on_map(&h, 0.1, 0.1);
    point(&mut h, foot);
    h.get_by_label("4 V at column 0, row 0");
}

#[test]
fn the_sliders_of_many_axes_stay_in_the_tile() {
    let names = [
        "temperature",
        "input voltage",
        "board revision",
        "load current",
        "frequency",
        "row",
        "column",
    ];
    let h = tile(level(names.iter().map(|name| even(name, 0.0, 2)).collect(), f64::from));
    let window = h.ctx.content_rect();
    for name in names.iter().take(5) {
        let slider = h.get_by_label(name).rect();
        assert!(window.contains_rect(slider), "the slider of {name}");
        assert!(slider.width() >= 40.0, "the slider of {name} can still be dragged");
    }
    assert!(window.contains_rect(h.get_by_label_contains("Colours: ").rect()));
}

/// The chart has a tip of its own over a name that it cuts, without what a click does.
#[test]
fn the_tooltip_of_an_axis_says_what_its_menu_does_where_its_name_is_cut() {
    let long = "output voltage of the amplifier behind the first filter";
    let mut h = tile(level(vec![even(long, 0.0, 2), even("column", 0.0, 2)], f64::from));
    h.set_size(vec2(400.0, 400.0));
    h.run_steps(SETTLED);
    let name = if spec(&h).up == long { "Up" } else { "Across" };
    h.get_by_label(name).hover();
    h.run_steps(SETTLED);
    h.get_by_label_contains("The axis of the grid that is drawn this way");
    h.get_by_label(long);
}

#[test]
fn the_axes_are_chosen_by_a_menu() {
    let mut h = tile(three_axes());
    choose(&mut h, "Up", "temperature");
    assert_eq!((spec(&h).across.as_str(), spec(&h).up.as_str()), ("column", "temperature"));
    let head = on_map(&h, 0.9, 0.95);
    point(&mut h, head);
    h.get_by_label("9 V at column 1, temperature 85 °C");
    choose(&mut h, "Across", "temperature");
    assert_eq!(
        (spec(&h).across.as_str(), spec(&h).up.as_str()),
        ("temperature", "column"),
        "the two changed places"
    );
}

#[test]
fn the_wheel_zooms_about_the_pointer_and_keeps_the_colours() {
    let mut h = tile(MemoryGrid::efficiency());
    let ends = |h: &Tile| {
        let node = h.get_by_label_contains("Colours: ");
        node.accesskit_node().label().expect("the ends")
    };
    let whole = ends(&h);
    // 12 V is the fifth of 13 cells
    let at = on_map(&h, 0.01, 4.5 / 13.0);
    wheel(&mut h, at, 200.0);
    let (across, up) = (spec(&h).across_range.expect("a part"), spec(&h).up_range.expect("a part"));
    assert!(up.contains(12.0) && up.hi - up.lo < 7.0, "{up:?}");
    assert!(across.hi < 2.0, "{across:?}");
    h.get_by_label_contains("at load current 0.05 A, input voltage 12 V");
    assert_eq!(ends(&h), whole, "a cell keeps its colour");
    assert_eq!(spec(&h).range, None);
    h.get_by_label("Fit all").click();
    h.run_steps(SETTLED);
    assert_eq!((spec(&h).across_range, spec(&h).up_range), (None, None));
}

#[test]
fn a_plain_wheel_moves_a_zoomed_map_and_leaves_a_whole_one() {
    let mut h = tile(MemoryGrid::efficiency());
    let middle = on_map(&h, 0.5, 0.5);
    turn(&mut h, middle, 60.0, egui::Modifiers::NONE);
    assert_eq!((spec(&h).across_range, spec(&h).up_range), (None, None), "the page's turn");
    wheel(&mut h, middle, 200.0);
    let before = (spec(&h).across_range.expect("a part"), spec(&h).up_range.expect("a part"));
    turn(&mut h, middle, 30.0, egui::Modifiers::NONE);
    let after = (spec(&h).across_range.expect("a part"), spec(&h).up_range.expect("a part"));
    assert_eq!(after.0, before.0);
    assert!(after.1.lo > before.1.lo, "turned up shows higher voltages: {after:?}");
}

#[test]
fn a_drag_moves_a_zoomed_map_and_a_double_click_shows_all() {
    let mut h = tile(MemoryGrid::efficiency());
    // a slow frame of the test's window is no slow second click
    h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 1.5);
    let middle = on_map(&h, 0.5, 0.5);
    wheel(&mut h, middle, 200.0);
    let before = (spec(&h).across_range.expect("a part"), spec(&h).up_range.expect("a part"));
    let to = middle + vec2(60.0, 40.0);
    h.hover_at(middle);
    h.drag_at(middle);
    h.hover_at(to);
    h.drop_at(to);
    h.run_steps(SETTLED);
    let after = (spec(&h).across_range.expect("a part"), spec(&h).up_range.expect("a part"));
    assert!(after.0.lo < before.0.lo, "to the right: lower loads come in");
    assert!(after.1.lo > before.1.lo, "down: higher voltages come in");
    let width = |range: ValueRange| range.hi - range.lo;
    assert!((width(after.0) - width(before.0)).abs() < 1e-6, "a move is no zoom");
    assert!(!has(&h, "Cut along load current at"), "a drag cuts nothing");

    click(&h, middle);
    click(&h, middle);
    h.run_steps(SETTLED);
    assert_eq!((spec(&h).across_range, spec(&h).up_range), (None, None));
    assert!(!has(&h, "Cut along load current at"), "a double-click cuts nothing");
}

#[test]
fn a_click_cuts_through_the_map_and_plots_the_cut_beneath() {
    let mut h = tile(MemoryGrid::efficiency());
    let lines = |h: &Tile| {
        let accent = ve_theme::Tokens::of(&h.ctx, h.ctx.theme()).colors.accent;
        let area = area(h);
        let mut ends = Vec::new();
        for shape in shapes(h) {
            if let Shape::LineSegment { points, stroke } = shape
                && stroke.color == accent
                && area.expand(1.0).contains(points[0])
                && area.expand(1.0).contains(points[1])
            {
                ends.push(points);
            }
        }
        ends
    };
    assert!(lines(&h).is_empty());
    let twelve = on_map(&h, 0.5, 4.5 / 13.0);
    click(&h, twelve);
    h.run_steps(SETTLED);
    let title = h.get_by_label("Cut along load current at input voltage 12 V");
    assert!(title.rect().top() >= area(&h).bottom());
    let [[from, to]] = lines(&h)[..] else {
        panic!("one line in the map")
    };
    assert_eq!(from.y, to.y);
    let share = (area(&h).bottom() - from.y) / area(&h).height();
    assert!((share - 4.5 / 13.0).abs() < 0.01, "at 12 V: {share}");

    choose(&mut h, "Cut along", "input voltage");
    h.get_by_label("Cut along input voltage at load current 0.05 A");
    let [[from, to]] = lines(&h)[..] else {
        panic!("one line in the map")
    };
    assert_eq!(from.x, to.x);
    h.get_by_label("Close cut").click();
    h.run_steps(SETTLED);
    assert!(!has(&h, "Cut along input voltage at"));
}

#[test]
fn a_cut_is_made_and_moved_by_keys() {
    let mut h = tile(MemoryGrid::efficiency());
    h.get_by_label("Cut").focus();
    h.key_press(Key::Enter);
    h.run_steps(SETTLED);
    h.get_by_label("Cut along load current at input voltage 8 V");
    h.get_by_label("Cut at input voltage").focus();
    h.key_press(Key::ArrowRight);
    h.run_steps(SETTLED);
    h.get_by_label("Cut along load current at input voltage 9 V");
}

#[test]
fn a_cut_that_moves_keeps_its_points_until_the_next_are_read() {
    let mut h = tile(MemoryGrid::efficiency());
    h.get_by_label("Cut").click();
    h.run_steps(SETTLED);
    h.get_by_label("Cut at input voltage").focus();
    h.step();
    h.key_down(Key::ArrowRight);
    for frame in 0..SETTLED {
        h.step();
        assert!(!has(&h, "Reading the table."), "frame {frame}");
    }
    h.key_up(Key::ArrowRight);
    h.run_steps(2);
    h.get_by_label("Cut along load current at input voltage 9 V");
}

#[test]
fn the_places_picked_in_a_cut_are_dropped_with_its_axis_alone() {
    let mut h = tile(MemoryGrid::efficiency());
    h.get_by_label("Cut").click();
    h.run_steps(SETTLED);
    let table = at("data/efficiency");
    let mut picked = Picked::default();
    picked.add_rows(Index::new(2)..Index::new(5));
    picked.clone().give(&h.ctx, &table);
    h.get_by_label("Cut at input voltage").focus();
    h.key_press(Key::ArrowRight);
    h.run_steps(SETTLED);
    assert_eq!(Picked::of(&h.ctx, &table), picked, "the same places of the next cut");
    choose(&mut h, "Cut along", "input voltage");
    assert!(Picked::of(&h.ctx, &table).rows().is_empty(), "no place of the other axis was picked");
}

#[test]
fn a_complex_grid_shows_a_part_its_size_or_its_angle() {
    let axes = vec![even("row", 0.0, 2), even("column", 0.0, 2)];
    let grid = level(axes, |_| 3.0).complex(vec![4.0; 4]).expect("a part each");
    let mut h = tile(grid);
    for (entry, shown, said) in [
        ("Imaginary part", Shown::Imaginary, "4 V at column 0, row 0"),
        ("Magnitude", Shown::Magnitude, "5 V at column 0, row 0"),
        ("Phase", Shown::Phase, "53.1301 ° at column 0, row 0"),
        ("Real part", Shown::Value, "3 V at column 0, row 0"),
    ] {
        choose_colours(&mut h, "Show", entry);
        assert_eq!(spec(&h).shown, shown);
        let foot = on_map(&h, 0.1, 0.1);
        point(&mut h, foot);
        h.get_by_label(said);
    }
}

#[test]
fn a_grid_of_single_numbers_has_no_parts_to_choose() {
    let mut h = tile(MemoryGrid::efficiency());
    h.get_by_label("Colour bar").click();
    h.run_steps(4);
    assert!(h.get_by_label("Show").accesskit_node().is_disabled());
    h.get_by_label("Show").click();
    h.run_steps(4);
    assert!(h.query_by_label("Magnitude").is_none());
}

#[test]
fn what_a_map_has_no_use_for_stays_and_says_why() {
    let mut h = tile(MemoryGrid::efficiency());
    for (name, why) in [
        ("Chart", "a grid shows as a map"),
        ("Steps", "steps run on tables, and this is a grid"),
        ("Add a curve of another table", "a map has no curves"),
        ("Stack", "a map has no curves"),
        ("Fit all", "the whole map is shown"),
        ("Fine lines", "the cells of a map cover them"),
    ] {
        assert!(h.get_by_label(name).accesskit_node().is_disabled(), "{name}");
        h.get_by_label(name).hover();
        h.run_steps(SETTLED);
        assert!(has(&h, why), "{name}");
    }
}

#[test]
fn a_grid_of_one_axis_says_that_a_map_needs_two() {
    let h = tile(level(vec![even("column", 0.0, 4)], f64::from));
    h.get_by_label_contains("This grid has one axis, column. A map needs two.");
    assert_eq!(h.state().spec(), None);
}

#[test]
fn a_grid_of_missing_cells_says_so() {
    let h = tile(level(vec![even("row", 0.0, 2), even("column", 0.0, 3)], |_| f64::NAN));
    h.get_by_label("All 6 cells here are missing.");
    assert!(!has(&h, "Colours: "), "no number, no scale");
}

#[test]
fn a_part_of_the_grid_without_a_cell_says_so() {
    let mut h = tile(MemoryGrid::efficiency());
    let nowhere = MapSpec { up_range: ValueRange::new(100.0, 200.0), ..spec(&h).clone() };
    h.state_mut().set_spec(nowhere);
    h.run_steps(SETTLED);
    h.get_by_label_contains("No cell lies in this part of the grid.");
}

#[test]
fn a_spec_that_does_not_fit_says_why() {
    let mut h = tile(MemoryGrid::efficiency());
    let first = spec(&h).clone();
    h.state_mut().set_spec(MapSpec { up: "humidity".into(), ..first.clone() });
    h.run_steps(SETTLED);
    h.get_by_label_contains("The map can't be shown: ");
    let endless = ValueRange { lo: f64::NAN, hi: 1.0 };
    h.state_mut().set_spec(MapSpec { up_range: Some(endless), ..first.clone() });
    h.run_steps(SETTLED);
    h.get_by_label_contains("is no range of numbers");
    h.state_mut().set_spec(first);
    h.run_steps(SETTLED);
    h.get_by_label("Map of efficiency");
}

#[test]
fn a_zoom_from_a_layout_has_the_colours_of_the_whole_map() {
    let grid = || level(vec![even("row", 0.0, 10), even("column", 0.0, 10)], f64::from);
    let mut h = tile(grid());
    let part = MapSpec {
        across_range: ValueRange::new(2.0, 4.0),
        up_range: ValueRange::new(2.0, 4.0),
        ..spec(&h).clone()
    };
    let open = OpenGrid::new(at("data/level"), Arc::new(grid()));
    let with_part = |reader| {
        let mut view = MapView::new(reader, open);
        view.set_spec(part.clone());
        view
    };
    h = shown(with_part, |view, ui| view.ui(ui));
    h.run_steps(SETTLED);
    h.get_by_label("Colours: 0 to 99 V");
    h.get_by_label("None of 9 cells is missing.");
    assert_eq!(spec(&h), &part);
}

#[test]
fn a_name_that_would_turn_the_text_is_written_out() {
    let mut h = tile(level(vec![even("row", 0.0, 2), even("\u{202e}column", 0.0, 2)], f64::from));
    let foot = on_map(&h, 0.1, 0.1);
    point(&mut h, foot);
    h.get_by_label("0 V at \\u{202e}column 0, row 0");
}

#[test]
fn a_button_draws_lines_of_equal_value_and_the_cells_are_read_all_the_same() {
    // a hill: its lines are rings
    let hill = |at: u32| 1600.0 - (f64::from(at % 40) - 20.0).powi(2) - (f64::from(at / 40) - 20.0).powi(2);
    let mut h = tile(level(vec![even("row", 0.0, 40), even("column", 0.0, 40)], hill));
    let corners = |h: &Tile| inked(h, area(h), ink(palette(h).outline)).len();
    let before = corners(&h);
    h.get_by_label("Contour lines").click();
    h.run_steps(SETTLED);
    assert!(corners(&h) > before + 100, "{} corners, {before} without lines", corners(&h));
    h.snapshot_options("data_map_contours", &sw_ui_testkit::snapshot_options());
    let foot = on_map(&h, 0.01, 0.01);
    point(&mut h, foot);
    h.get_by_label("800 V at column 0, row 0");
    h.get_by_label("Contour lines").click();
    h.run_steps(SETTLED);
    assert_eq!(corners(&h), before);
}

#[test]
fn a_box_with_shift_zooms_to_it() {
    let mut h = tile(MemoryGrid::efficiency());
    let (from, to) = (on_map(&h, 0.25, 0.25), on_map(&h, 0.75, 0.5));
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    h.hover_at(from);
    for (at, pressed) in [(from, true), (to, false)] {
        h.hover_at(at);
        h.step();
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::SHIFT,
        });
        h.step();
    }
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(SETTLED);
    let (across, up) = (spec(&h).across_range.expect("a part"), spec(&h).up_range.expect("a part"));
    // 13 cells of 1 V from 7.5 V
    assert!((up.lo - 10.75).abs() < 0.2 && (up.hi - 14.0).abs() < 0.2, "{up:?}");
    assert!(across.lo > 0.5 && across.hi < 2.5, "{across:?}");
    assert!(!has(&h, "Cut along load current at"), "it cuts nothing");
}
