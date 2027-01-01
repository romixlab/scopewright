//! The names of the axes as their menus: a click on the name of an axis opens its columns, its scale and its fit (DATA-5).

use super::edit::{AxisName, Change};
use super::menu;
use super::shown::Laid;
use super::{PlotView, chart};
use crate::controls::spot::{self, BARE, CARET, Lies, Sign};
use crate::rows;
use egui::{Id, Popup, Rect, Response, Ui, UiBuilder, vec2};
use eventfull_dataset_view::{PlotSpec, Side};
use ve_chart::{AxisPart, NameRoom};
use ww_si::Index;

/// The room of the sign of a curve before the name of its axis, in points.
const SIGN: f32 = 20.0;
/// What stands at the right where no curve does.
const FREE: &str = "+ Right axis";

impl PlotView {
    /// Keeps room beside the names of the axes: for the caret of each menu, for the sign of a curve that has an axis alone, and
    /// for the offer of a right axis.
    pub(super) fn make_name_room(&mut self, ui: &Ui, spec: &PlotSpec) {
        let before = |side| if self.sole(spec, side).is_some() { SIGN } else { 0.0 };
        let mut room = NameRoom::default();
        room.after = CARET;
        (room.before_left, room.before_right) = (before(Side::Left), before(Side::Right));
        room.free_right = if has_curve(spec, AxisName::Right) {
            0.0
        } else {
            rows::button_text(ui, FREE) + CARET
        };
        self.view.set_name_room(room);
    }

    /// The only curve of `spec` at `side`, where there are more in the plot: its sign stands before the name of the axis. None
    /// for a family, whose curve is one for each table.
    fn sole(&self, spec: &PlotSpec, side: Side) -> Option<usize> {
        sole(spec, side).filter(|_| self.overlays.is_empty())
    }

    /// The tips of the buttons at the names of the axes, as these lay in the last frame. They come before the chart: it has a
    /// tip of its own over a name that is cut, and only the first one of a frame shows.
    pub(super) fn axis_tips(&self, ui: &Ui, own: &PlotSpec) {
        let Some(chart) = self.chart_id else {
            return;
        };
        for axis in AxisName::ALL {
            if let Some(button) = ui.ctx().read_response(button_id(chart, axis)) {
                menu::axis_tip(own, self.table.source.columns(), axis).show(button);
            }
        }
    }

    /// The menus at the names of the axes of the chart `laid`, or beside it where it drew no name. `own` is the spec a person
    /// changes, `spec` the one that is drawn.
    pub(super) fn axis_menus(&self, ui: &mut Ui, laid: &Laid, (own, spec): (&PlotSpec, &PlotSpec), changes: &mut Vec<Change>) {
        let lies = Lies { origin: laid.origin, room: laid.room, area: laid.marks.rect };
        for axis in AxisName::ALL {
            let side = chart::side_of(axis);
            let place = spot::named(self.view.scene(), &lies, AxisPart::Axis(side));
            let (rect, sign) = match place {
                Some((rect, true)) => (rect, Sign::Offer(FREE)),
                Some((rect, false)) => (rect, Sign::Caret),
                None if has_curve(spec, axis) => (spot::bare(&lies, side), Sign::Caret),
                None => (spot::bare(&lies, side), Sign::Plus),
            };
            let id = button_id(laid.marks.id, axis);
            let button = spot::button(ui, (id, rect), sign, &self.axis_name(own, axis));
            let sole = axis.side().and_then(|side| self.sole(spec, side));
            if let Some(curve) = sole.filter(|_| sign == Sign::Caret && rect.width() > SIGN + BARE.x) {
                let left = Rect::from_min_size(rect.min, vec2(SIGN, rect.height()));
                let mut child = ui.new_child(UiBuilder::new().max_rect(left).id_salt(("axis-sign", axis.title())));
                let look = self.tables.look_of(spec.curves.len(), 0, curve);
                ve_chart_ui::swatch(&mut child, &chart::look(Index::new(look)));
            }
            self.axis_menu(&button, own, axis, changes);
        }
    }

    /// The buttons of the axes in a row, where there is no chart that has their names.
    pub(super) fn axis_row(&self, ui: &mut Ui, spec: &PlotSpec, changes: &mut Vec<Change>) {
        ui.horizontal_wrapped(|ui| {
            for axis in AxisName::ALL {
                let button = ui.button(self.axis_name(spec, axis));
                let button = menu::axis_tip(spec, self.table.source.columns(), axis).show(button);
                self.axis_menu(&button, spec, axis, changes);
            }
        });
    }

    fn axis_name(&self, spec: &PlotSpec, axis: AxisName) -> String {
        menu::axis_name(spec, self.table.source.columns(), axis)
    }

    /// Makes `button` the one that opens the menu of `axis`.
    fn axis_menu(&self, button: &Response, spec: &PlotSpec, axis: AxisName, changes: &mut Vec<Change>) {
        Popup::menu(button).show(|ui| {
            let columns = self.table.source.columns();
            menu::axis(ui, spec, columns, axis, changes, &|ui, more, changes| self.more(ui, spec, more, changes));
        });
    }
}

/// The button at the name of `axis` over the chart `chart`.
fn button_id(chart: Id, axis: AxisName) -> Id {
    chart.with(("axis-menu", axis.title()))
}

/// Whether something stands on `axis` in the plot of `spec`.
fn has_curve(spec: &PlotSpec, axis: AxisName) -> bool {
    axis.side().is_none_or(|side| spec.curves.iter().any(|curve| curve.side == side))
}

/// The only curve at `side` of a plot of several.
fn sole(spec: &PlotSpec, side: Side) -> Option<usize> {
    let mut here = spec.curves.iter().enumerate().filter(|(_, curve)| curve.side == side);
    let (at, _) = here.next()?;
    (spec.curves.len() > 1 && here.next().is_none()).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_dataset_view::{CurveSpec, Drawn};

    #[test]
    fn a_curve_alone_on_its_axis_has_its_sign_there_but_not_alone_in_the_plot() {
        let curve = |column: &str, side| CurveSpec { column: column.to_owned(), side, drawn: Drawn::Line };
        let one = PlotSpec { curves: vec![curve("a", Side::Left)], ..PlotSpec::default() };
        assert_eq!(sole(&one, Side::Left), None);
        let two = PlotSpec {
            curves: vec![curve("a", Side::Left), curve("b", Side::Right)],
            ..PlotSpec::default()
        };
        assert_eq!((sole(&two, Side::Left), sole(&two, Side::Right)), (Some(0), Some(1)));
        let both = PlotSpec {
            curves: vec![curve("a", Side::Left), curve("b", Side::Left)],
            ..PlotSpec::default()
        };
        assert_eq!(sole(&both, Side::Left), None);
    }
}
