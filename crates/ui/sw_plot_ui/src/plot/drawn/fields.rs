//! The buttons and the fields of what is drawn without a plot, for a table that is not there yet or not any more.

use super::item::{Field, Item};
use super::place::Axes;
use super::state::Shown;
use super::{Drawing, Drawn, DrawnOn, say};
use crate::controls;
use egui::Ui;
use eventfull_dataset::Unit;
use eventfull_dataset_view::{Scale, ValueAxis, ValueRange};

/// How long the axis is taken to be, in points: it says what a point of a drag of a field is worth.
const LEN: f64 = 500.0;
/// The room beside what is drawn, as a share of its span.
const BESIDE: f64 = 0.25;
/// The room beside a single place, as a share of its value.
const BESIDE_ONE: f64 = 0.1;

/// What is drawn, to be typed where no plot is. Nothing can be added while nothing is drawn: there is no axis then.
pub struct DrawnFields(Drawing);

impl DrawnFields {
    /// The fields of `on`.
    pub fn new(on: DrawnOn) -> Self {
        Self(Drawing::new(on))
    }

    /// Draws them for `on`, what the caller has now. What is drawn, once after it changed.
    pub fn ui(&mut self, ui: &mut Ui, on: DrawnOn) -> Option<Drawn> {
        let drawing = &mut self.0;
        drawing.set(on);
        drawing.shown = shown(&drawing.value);
        if drawing.chosen.is_none() && !drawing.value.is_empty() {
            drawing.chosen = Some(0);
        }
        drawing.escape(ui);
        let groups = [drawing.group(ui.ctx())];
        let clicked = controls::bar(ui, "drawn-fields", &groups, &mut |ui, _| drawing.list_menu(ui));
        if let Some(tool) = clicked {
            drawing.pick(tool);
        }
        drawing.fields_line(ui);
        drawing.take()
    }
}

/// The axes that hold all of `drawn`, in its own unit. `None` where nothing is drawn.
fn shown(drawn: &Drawn) -> Option<Shown> {
    let items = drawn.items();
    let numbers = |fields: &'static [Field]| {
        let all = items.iter().flat_map(move |item: &Item| fields.iter().filter_map(move |field| item.get(*field)));
        all.filter(|number| number.is_finite())
    };
    let places = || numbers(&[Field::Place, Field::From, Field::To, Field::Middle]);
    let lo = places().reduce(f64::min)?;
    let hi = places().reduce(f64::max)?;
    let width = numbers(&[Field::Width]).fold(0.0, f64::max);
    let room = ((hi - lo) * BESIDE).max(width);
    let room = if room > 0.0 { room } else { (hi.abs() * BESIDE_ONE).max(1.0) };
    let height = numbers(&[Field::Height]).map(f64::abs).fold(1.0, f64::max);
    let axis = |lo, hi| ValueAxis { scale: Scale::Linear, range: ValueRange { lo, hi }, len_px: LEN };
    Some(Shown {
        axes: Axes { across: axis(lo - room, hi + room), up: axis(0.0, 2.0 * height) },
        units: say::Units { across: Unit::from(drawn.unit()), up: Unit::from("") },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_table_api::{DrawnPlacesOwned, DrawnRegionsOwned, Region};

    #[test]
    fn the_axes_hold_what_is_drawn_in_its_own_unit() {
        let regions = vec![Region { from: 10.0, to: 20.0 }, Region { from: 40.0, to: 50.0 }];
        let drawn = Drawn::Regions(DrawnRegionsOwned { unit: "nm".to_owned(), regions });
        let found = shown(&drawn).expect("two regions");
        assert_eq!(found.axes.across.range, ValueRange { lo: 0.0, hi: 60.0 });
        assert_eq!(found.units.across.symbol(), "nm");
    }

    #[test]
    fn a_single_place_has_room_beside_it_and_nothing_has_no_axis() {
        let places = |places: &[f64]| Drawn::Places(DrawnPlacesOwned { unit: "V".to_owned(), places: places.to_vec() });
        let found = shown(&places(&[0.0])).expect("a place");
        assert_eq!(found.axes.across.range, ValueRange { lo: -1.0, hi: 1.0 });
        assert!(shown(&places(&[])).is_none());
    }
}
