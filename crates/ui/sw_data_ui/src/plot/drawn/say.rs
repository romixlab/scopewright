//! What is said of the things drawn: names for a screen reader, tooltips and reasons.

use super::item::{Item, Kind};
use super::place::{Handle, Part};
use crate::plot::words::amount;
use crate::plot::words::first_upper;
use eventfull_dataset::Unit;
use ww_si::{Count, units};

/// The units of the axes what is drawn stands on.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Units {
    pub(super) across: Unit,
    pub(super) up: Unit,
}

/// `region 2`.
pub(super) fn name(kind: Kind, at: usize) -> String {
    format!("{} {}", kind.one(), at.saturating_add(1))
}

/// `Region 2: 3 V to 5 V`.
pub(super) fn item(kind: Kind, at: usize, item: Item, units: &Units) -> String {
    let across = |value: f64| amount(value, &units.across);
    let numbers = match item {
        Item::Place(place) => across(place),
        Item::Region(region) => format!("{} to {}", across(region.from), across(region.to)),
        Item::Band(band) => {
            let height = band
                .height
                .map_or_else(|| "height found by itself".to_owned(), |height| format!("{} high", amount(height, &units.up)));
            format!("at {}, {} wide, {height}", across(band.place), across(band.width))
        }
    };
    format!("{}: {numbers}", first_upper(&name(kind, at)))
}

/// What a screen reader calls `handle` of `of`: `Region 2, lower end: 3 V`. The handle of all of an item has the
/// numbers of the item.
pub(super) fn handle(kind: Kind, handle: &Handle, of: Item, units: &Units) -> String {
    let across = |value: f64| amount(value, &units.across);
    let part = match (handle.part, of) {
        (Part::Low, Item::Region(region)) => format!("lower end: {}", across(region.from)),
        (Part::High, Item::Region(region)) => format!("upper end: {}", across(region.to)),
        (Part::Low, Item::Band(band)) => format!("lower edge: {} wide", across(band.width)),
        (Part::High, Item::Band(band)) => format!("upper edge: {} wide", across(band.width)),
        (Part::Height, Item::Band(band)) => {
            let height = band.height.map_or_else(|| "found by itself".to_owned(), |height| amount(height, &units.up));
            format!("height: {height}")
        }
        _ => return item(kind, handle.at, of, units),
    };
    format!("{}, {part}", first_upper(&name(kind, handle.at)))
}

/// What a handle does, for its tooltip.
pub(super) fn does(kind: Kind, handle: &Handle) -> String {
    let one = kind.one();
    let drag = match (handle.part, kind) {
        (Part::Whole, _) => format!("Drag it to move the {one}."),
        (Part::Height, _) => "Drag it up or down to set the height.".to_owned(),
        (_, Kind::Band) => "Drag it to set the width. The middle stays.".to_owned(),
        _ => format!("Drag it to move this end of the {one}."),
    };
    let keys = if handle.part == Part::Height {
        "up and down"
    } else {
        "left and right"
    };
    let beyond = if handle.is_beyond {
        " It lies outside the shown span; the handle waits at the edge."
    } else {
        ""
    };
    format!(
        "{drag}{beyond} The arrow keys {keys} move it by a point, with Shift by ten. Delete removes the {one}, Escape gives a \
         drag back. A click chooses it, and the next one under it with each click more."
    )
}

/// Why what was drawn on an axis in `drawn` is not drawn over one in `here`. Both units come from outside.
pub(super) fn other_unit(kind: Kind, drawn: &str, here: &str) -> String {
    let unit = |unit: &str| {
        if unit.is_empty() {
            "no unit".to_owned()
        } else {
            sw_panels::shown_name(unit)
        }
    };
    format!(
        "the {} were drawn on an axis in {}, and this one is in {}. Numbers are not converted. Lay a column in {} across to see them.",
        kind.many(),
        unit(drawn),
        unit(here),
        unit(drawn),
    )
}

/// Why no more go in where `drawn` are.
pub(super) fn full(kind: Kind, drawn: Count<units::Item, u64>, items_max: Count<units::Item, u64>) -> String {
    let (drawn, most) = (drawn.get(), items_max.get());
    let there = if drawn == 1 {
        format!("there is 1 {}", kind.one())
    } else {
        format!("there are {drawn} {}", kind.many())
    };
    format!("{there}, and {most} is the most that may be drawn. Remove one first.")
}

/// `value` with every digit it has, for a field: what is read back is the same number.
pub(super) fn exact(value: f64) -> String {
    let size = value.abs();
    if size == 0.0 || (1e-4..1e9).contains(&size) {
        value.to_string()
    } else {
        format!("{value:e}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_table_api::{DrawnBand, Region};

    fn units() -> Units {
        Units { across: Unit::from("V"), up: Unit::from("A") }
    }

    #[test]
    fn an_item_says_its_numbers_with_the_units_of_the_axes() {
        let region = Item::Region(Region { from: 3.0, to: 5.5 });
        let band = |height| Item::Band(DrawnBand { place: 3.0, width: 0.5, height });
        assert_eq!(item(Kind::Place, 0, Item::Place(3.0), &units()), "Place 1: 3 V");
        assert_eq!(item(Kind::Region, 1, region, &units()), "Region 2: 3 V to 5.5 V");
        assert_eq!(item(Kind::Band, 0, band(None), &units()), "Band 1: at 3 V, 0.5 V wide, height found by itself");
        assert_eq!(item(Kind::Band, 0, band(Some(2.0)), &units()), "Band 1: at 3 V, 0.5 V wide, 2 A high");
    }

    #[test]
    fn a_unit_from_outside_is_cleaned_and_cut() {
        let long = "x".repeat(1000);
        let why = other_unit(Kind::Place, "m\u{202e}V", &long);
        assert!(!why.contains('\u{202e}'), "{why}");
        assert!(why.len() < 400, "{} bytes", why.len());
        assert!(other_unit(Kind::Place, "V", "").contains("in no unit"));
    }

    #[test]
    fn a_field_gives_back_the_number_it_shows() {
        for value in [0.0, 0.1 + 0.2, -3.5, 1e-7, 1.234_567_890_123_4e200, f64::MIN_POSITIVE, f64::MAX] {
            assert_eq!(exact(value).parse::<f64>().ok(), Some(value));
        }
    }

    #[test]
    fn the_most_is_said_with_what_is_there() {
        assert_eq!(
            full(Kind::Place, Count::new(1), Count::new(1)),
            "there is 1 place, and 1 is the most that may be drawn. Remove one first."
        );
        assert!(full(Kind::Band, Count::new(9), Count::new(8)).starts_with("there are 9 bands, and 8 is the most"));
    }
}
