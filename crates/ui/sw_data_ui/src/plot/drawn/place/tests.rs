use super::*;
use eventfull_dataset_view::ValueRange;
use eventfull_table_api::{DrawnBandsOwned, DrawnPlacesOwned, DrawnRegionsOwned};

const LEN: f64 = 500.0;
const HIGH: f64 = 200.0;

/// An axis of 500 points. One whose `hi` is below its `lo` falls to the right.
fn axis(scale: Scale, lo: f64, hi: f64) -> ValueAxis {
    ValueAxis { scale, range: ValueRange { lo, hi }, len_px: LEN }
}

fn axes(across: ValueAxis) -> Axes {
    let up = ValueAxis {
        scale: Scale::Linear,
        range: ValueRange { lo: 0.0, hi: 20.0 },
        len_px: HIGH,
    };
    Axes { across, up }
}

/// 0 to 10 over 500 points: 50 points for 1.
fn rising() -> Axes {
    axes(axis(Scale::Linear, 0.0, 10.0))
}

fn falling() -> Axes {
    axes(axis(Scale::Linear, 10.0, 0.0))
}

/// 1 to 1e5 over 500 points: a decade each 100.
fn log() -> Axes {
    axes(axis(Scale::Log, 1.0, 1e5))
}

fn region(from: f64, to: f64) -> Item {
    Item::Region(Region { from, to })
}

fn band(place: f64, width: f64, height: Option<f64>) -> Item {
    Item::Band(DrawnBand { place, width, height })
}

fn regions(ends: &[(f64, f64)]) -> Drawn {
    let regions = ends.iter().map(|&(from, to)| Region { from, to }).collect();
    Drawn::Regions(DrawnRegionsOwned { unit: String::new(), regions })
}

fn bands(all: &[(f64, f64, Option<f64>)]) -> Drawn {
    let bands = all.iter().map(|&(place, width, height)| DrawnBand { place, width, height }).collect();
    Drawn::Bands(DrawnBandsOwned { unit: String::new(), bands })
}

fn places(places: &[f64]) -> Drawn {
    Drawn::Places(DrawnPlacesOwned { unit: String::new(), places: places.to_vec() })
}

/// The handle of `part` of the item `at`.
fn of(handles: &[Handle], at: usize, part: Part) -> Handle {
    let found = handles.iter().find(|handle| handle.at == at && handle.part == part);
    *found.unwrap_or_else(|| panic!("{part:?} of {at} has no handle"))
}

fn parts(handles: &[Handle]) -> Vec<(usize, Part)> {
    handles.iter().map(|handle| (handle.at, handle.part)).collect()
}

#[test]
fn a_move_to_the_right_raises_a_value_or_lowers_it_as_the_axis_goes() {
    assert_eq!(moved(Item::Place(2.0), Part::Whole, &rising(), 50.0), Some(Item::Place(3.0)));
    assert_eq!(moved(Item::Place(2.0), Part::Whole, &falling(), 50.0), Some(Item::Place(1.0)));
    assert_eq!(moved(Item::Place(100.0), Part::Whole, &log(), 100.0), Some(Item::Place(1000.0)));
}

#[test]
fn a_region_keeps_its_width_and_on_a_log_axis_its_ratio() {
    assert_eq!(moved(region(2.0, 4.0), Part::Whole, &rising(), 50.0), Some(region(3.0, 5.0)));
    assert_eq!(moved(region(2.0, 4.0), Part::Whole, &falling(), 50.0), Some(region(1.0, 3.0)));
    assert_eq!(moved(region(10.0, 100.0), Part::Whole, &log(), 100.0), Some(region(100.0, 1000.0)));
}

#[test]
fn a_region_that_begins_at_0_moves_on_a_log_axis_by_its_other_end() {
    assert_eq!(moved(region(0.0, 100.0), Part::Whole, &log(), 100.0), Some(region(900.0, 1000.0)));
    assert_eq!(moved(region(0.0, 100.0), Part::Low, &log(), 10.0), None, "that end has no place");
    assert_eq!(moved(region(-5.0, -1.0), Part::Whole, &log(), 10.0), None, "neither end has one");
}

#[test]
fn an_edge_moves_alone_and_never_past_the_other() {
    for (axes, right) in [(rising(), 1.0), (falling(), -1.0)] {
        assert_eq!(moved(region(2.0, 4.0), Part::Low, &axes, 50.0 * right), Some(region(3.0, 4.0)));
        assert_eq!(moved(region(2.0, 4.0), Part::Low, &axes, 400.0 * right), Some(region(4.0, 4.0)));
        assert_eq!(moved(region(2.0, 4.0), Part::High, &axes, 50.0 * right), Some(region(2.0, 5.0)));
        assert_eq!(moved(region(2.0, 4.0), Part::High, &axes, -400.0 * right), Some(region(2.0, 2.0)));
    }
}

#[test]
fn either_edge_of_a_band_widens_it_about_its_middle() {
    let narrow = band(5.0, 2.0, None);
    assert_eq!(moved(narrow, Part::Low, &rising(), -50.0), Some(band(5.0, 4.0, None)));
    assert_eq!(moved(narrow, Part::High, &rising(), 50.0), Some(band(5.0, 4.0, None)));
    assert_eq!(moved(narrow, Part::High, &falling(), -50.0), Some(band(5.0, 4.0, None)));
    assert_eq!(moved(narrow, Part::Whole, &rising(), 50.0), Some(band(6.0, 2.0, None)));
}

#[test]
fn a_band_never_loses_its_width() {
    let Some(Item::Band(band)) = moved(band(5.0, 2.0, None), Part::High, &rising(), -300.0) else {
        panic!("the band is there");
    };
    assert!(band.width > 0.0 && band.width < 0.05, "{} is about a point", band.width);
}

#[test]
fn a_band_narrower_than_a_point_does_not_widen_by_an_edge_moved_inwards() {
    let narrow = band(5.0, 0.001, None);
    assert_eq!(moved(narrow, Part::High, &rising(), -1.0), Some(narrow));
    assert_eq!(moved(narrow, Part::Low, &rising(), 1.0), Some(narrow));
}

#[test]
fn a_height_moves_along_its_own_axis() {
    let high = band(5.0, 2.0, Some(10.0));
    assert_eq!(moved(high, Part::Height, &rising(), 20.0), Some(band(5.0, 2.0, Some(12.0))));
    assert_eq!(moved(band(5.0, 2.0, None), Part::Height, &rising(), 20.0), None);
    assert_eq!(moved(region(2.0, 4.0), Part::Height, &rising(), 20.0), None);
}

#[test]
fn nothing_leaves_the_numbers_an_axis_has() {
    assert_eq!(moved(Item::Place(5.0), Part::Whole, &rising(), f64::NAN), None);
    assert_eq!(moved(Item::Place(5.0), Part::Whole, &rising(), f64::INFINITY), None);
    let wide = axes(axis(Scale::Log, 1e-150, 1e150));
    let Some(Item::Place(place)) = moved(Item::Place(1e-149), Part::Whole, &wide, -5.0) else {
        panic!("the place is there");
    };
    assert!(place > 0.0, "a place on a log axis stays above 0");
}

#[test]
fn a_hand_leaves_no_more_digits_than_a_point_is_worth() {
    let axes = axes(axis(Scale::Linear, 0.0, 7.0));
    let Some(Item::Place(place)) = moved(Item::Place(1.0), Part::Whole, &axes, 33.3) else {
        panic!("the place is there");
    };
    assert!((place - 1.4662).abs() < 0.014 / 2.0);
    assert!(place.to_string().len() <= 6, "{place} is short");
}

#[test]
fn a_move_of_nothing_keeps_every_digit() {
    let exact = Item::Place(std::f64::consts::PI);
    assert_eq!(moved(exact, Part::Whole, &rising(), 0.0), Some(exact));
}

#[test]
fn the_handles_lie_beside_the_edges_and_between_them() {
    let handles = handles(&regions(&[(2.0, 4.0)]), &rising(), None);
    assert_eq!(parts(&handles), [(0, Part::Whole), (0, Part::Low), (0, Part::High)]);
    assert_eq!(of(&handles, 0, Part::Whole).rect.x_range(), egui::Rangef::new(100.0, 200.0));
    assert_eq!(of(&handles, 0, Part::Low).rect.x_range(), egui::Rangef::new(100.0 - KNOB, 100.0));
    assert_eq!(of(&handles, 0, Part::High).rect.x_range(), egui::Rangef::new(200.0, 200.0 + KNOB));
}

#[test]
fn on_a_falling_axis_the_lower_end_is_at_the_right() {
    let handles = handles(&regions(&[(2.0, 4.0)]), &falling(), None);
    assert_eq!(of(&handles, 0, Part::High).rect.right(), 300.0);
    assert_eq!(of(&handles, 0, Part::Low).rect.left(), 400.0);
}

#[test]
fn a_handle_never_leaves_the_area_nor_gets_too_small_to_take() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(LEN as f32, HIGH as f32));
    let drawn = bands(&[
        (0.0, 1e-9, Some(1e9)),
        (10.0, 0.1, Some(-3.0)),
        (-50.0, 1.0, Some(3.0)),
        (5.0, 1e9, None),
    ]);
    for axes in [rising(), falling(), log()] {
        for chosen in 0..drawn.len() {
            for handle in handles(&drawn, &axes, Some(chosen)) {
                if handle.part != Part::Height {
                    assert!(area.contains_rect(handle.rect), "{handle:?} leaves the area");
                }
                assert!(area.contains(handle.rect.center()), "{handle:?} leaves the area");
                assert!(handle.rect.width() > KNOB - 0.1, "{handle:?} is too narrow");
            }
        }
    }
}

#[test]
fn of_what_is_outside_only_the_chosen_one_has_handles_at_the_edge() {
    let drawn = regions(&[(2.0, 4.0), (20.0, 30.0)]);
    assert!(handles(&drawn, &rising(), None).iter().all(|handle| handle.at == 0));
    let handles = handles(&drawn, &rising(), Some(1));
    let own = of(&handles, 1, Part::Whole);
    assert!(own.is_beyond);
    assert_eq!(own.rect.right(), LEN as f32);
    assert!(of(&handles, 1, Part::Low).is_beyond);
}

#[test]
fn an_edge_without_a_place_on_a_log_axis_has_no_handle() {
    let handles = handles(&regions(&[(-1.0, 100.0)]), &log(), Some(0));
    assert_eq!(parts(&handles), [(0, Part::Whole), (0, Part::High)]);
    assert_eq!(of(&handles, 0, Part::Whole).rect.x_range(), egui::Rangef::new(0.0, 200.0));
}

#[test]
fn a_height_has_a_handle_while_its_band_is_chosen() {
    let drawn = bands(&[(5.0, 2.0, Some(10.0)), (8.0, 1.0, None)]);
    assert!(handles(&drawn, &rising(), Some(1)).iter().all(|handle| handle.part != Part::Height));
    let handles = handles(&drawn, &rising(), Some(0));
    assert_eq!(of(&handles, 0, Part::Height).rect.center(), pos2(250.0, 100.0));
}

#[test]
fn a_height_without_a_place_on_a_log_axis_has_no_handle() {
    let mut axes = rising();
    axes.up = ValueAxis { len_px: HIGH, ..log().across };
    let has_height = |height| {
        let handles = handles(&bands(&[(5.0, 2.0, Some(height))]), &axes, Some(0));
        handles.iter().any(|handle| handle.part == Part::Height)
    };
    assert!(has_height(10.0));
    assert!(!has_height(0.0), "a drag would do nothing");
}

#[test]
fn a_press_takes_the_chosen_one_then_the_narrowest() {
    let handles = handles(&regions(&[(1.0, 9.0), (4.0, 6.0)]), &rising(), None);
    let at = |x: f32, chosen| hit(&handles, pos2(x, 5.0), chosen).map(|handle| (handle.at, handle.part));
    assert_eq!(at(250.0, None), Some((1, Part::Whole)));
    assert_eq!(at(250.0, Some(0)), Some((0, Part::Whole)));
    assert_eq!(at(195.0, None), Some((1, Part::Low)));
    assert_eq!(at(100.0, None), Some((0, Part::Whole)));
    assert_eq!(at(20.0, None), None);
    assert_eq!(hit(&handles, pos2(250.0, RAIL + 1.0), None), None, "below the handles the plot has the pointer");
}

#[test]
fn a_press_on_one_outside_moves_all_of_it() {
    let handles = handles(&regions(&[(20.0, 30.0)]), &rising(), Some(0));
    let taken = hit(&handles, pos2(LEN as f32 - 2.0, 5.0), Some(0)).expect("a handle at the edge");
    assert_eq!(taken.part, Part::Whole);
}

#[test]
fn clicks_go_through_what_lies_over_each_other() {
    let handles = handles(&regions(&[(1.0, 9.0), (4.0, 6.0), (4.5, 5.5), (0.0, 0.2)]), &rising(), None);
    let next = |chosen| next_under(&handles, pos2(250.0, 5.0), chosen);
    assert_eq!(next(None), Some(2));
    assert_eq!(next(Some(2)), Some(1));
    assert_eq!(next(Some(1)), Some(0));
    assert_eq!(next(Some(0)), Some(2));
    assert_eq!(next(Some(3)), Some(2), "one that is elsewhere does not count");
    assert_eq!(next_under(&handles, pos2(480.0, 5.0), None), None);
}

#[test]
fn a_new_item_is_right_on_every_axis_and_at_every_place() {
    for axes in [rising(), falling(), log()] {
        for kind in [Kind::Place, Kind::Region, Kind::Band] {
            for at in [0.0, 1.0, 250.0, LEN] {
                let item = new_item(kind, &axes.across, at, new_half(&axes.across));
                let item = item.unwrap_or_else(|| panic!("no {kind:?} at {at}"));
                assert!(item.is_right(), "{item:?}");
                assert!(is_in_view(item, &axes.across), "{item:?}");
            }
        }
    }
    assert_eq!(new_item(Kind::Region, &falling().across, 250.0, 50.0), Some(region(4.0, 6.0)));
    assert_eq!(new_item(Kind::Band, &rising().across, 250.0, 50.0), Some(band(5.0, 2.0, None)));
}

#[test]
fn a_new_item_goes_into_the_widest_gap() {
    let axis = rising().across;
    assert_eq!(free_place(&axis, &[]), (250.0, 50.0));
    assert_eq!(free_place(&axis, &[region(0.0, 6.0)]), (400.0, 50.0));
    let (at, half) = free_place(&axis, &[region(0.0, 4.0), region(5.0, 10.0), region(1.0, 2.0)]);
    assert_eq!((at, half), (225.0, 12.5));
    assert_eq!(free_place(&axis, &[region(-5.0, 50.0)]), (250.0, 50.0), "there is no gap");
    assert_eq!(free_place(&axis, &[region(90.0, 95.0)]), (250.0, 50.0), "what is outside takes no room");
}

#[test]
fn a_shade_is_clipped_and_its_lines_are_those_in_the_area() {
    let shades = shades(&regions(&[(-5.0, 4.0), (20.0, 30.0)]), &rising());
    let [shade] = shades.as_slice() else {
        panic!("one lies in the area: {shades:?}");
    };
    assert_eq!((shade.left, shade.right), (0.0, 200.0));
    assert_eq!(shade.lines, [None, Some(200.0)]);
}

#[test]
fn a_shade_has_the_height_of_its_band() {
    let shades = shades(&bands(&[(5.0, 2.0, Some(5.0)), (5.0, 2.0, None)]), &rising());
    let heights: Vec<_> = shades.iter().map(|shade| shade.height).collect();
    assert_eq!(heights, [Some(150.0), None]);
    assert!(shades.iter().all(|shade| shade.middle == Some(250.0)));
}

#[test]
fn a_place_has_one_handle_and_no_width() {
    let drawn = places(&[5.0]);
    let handles = handles(&drawn, &rising(), Some(0));
    assert_eq!(parts(&handles), [(0, Part::Whole)]);
    assert_eq!(of(&handles, 0, Part::Whole).rect.center().x, 250.0);
    let shades = shades(&drawn, &rising());
    assert!(shades.iter().all(|shade| shade.left == shade.right && shade.middle == Some(250.0)));
}

#[test]
fn a_field_steps_by_a_point() {
    assert!((step(&rising().across, 3.0) - 0.02).abs() < 1e-12);
    assert!((step(&falling().across, 3.0) - 0.02).abs() < 1e-12);
    assert!(step(&log().across, -3.0) > 0.0, "a value without a place still has a step");
}
