//! The menus of the axes and of the curves.

use super::edit::{AxisName, CURVES_MAX, Change, other};
use super::words;
use egui::{Button, ScrollArea, Ui};
use eventfull_dataset::{Column, Columns};
use eventfull_dataset_view::{Across, Drawn, PlotSpec, Scale, Side};
use ve_theme::Tip;

/// The narrowest a menu is, in points.
pub(super) const WIDTH: f32 = 220.0;
/// The highest the list of columns gets before it scrolls, in points.
pub(super) const LIST: f32 = 240.0;
/// The looks of a curve, with what a menu calls them.
pub(super) const LOOKS: [(Drawn, &str); 4] = [
    (Drawn::Line, "Line"),
    (Drawn::Points, "Points"),
    (Drawn::LineAndPoints, "Line and points"),
    (Drawn::Bars, "Bars"),
];

/// What a menu has beside the spec: [PlotView::more](super::PlotView::more) draws it.
pub(super) enum More {
    /// The curves of other tables, for the axis at the side.
    Table(Side),
    /// The scale and the shift of the curve at the place.
    Curve(usize),
}

/// Draws a [More] in a menu.
pub(super) type MoreUi<'a> = &'a dyn Fn(&mut Ui, More, &mut Vec<Change>);

/// Why `axis` does not take the column named `column`; `None` where it does.
pub(super) fn refusal(spec: &PlotSpec, columns: &Columns, axis: AxisName, column: &str) -> Option<String> {
    let taken = match axis.side() {
        None => columns.find_number(column).map(|_| ()).map_err(|why| words::said(&why)),
        Some(side) => spec.takes(columns, column, side).map_err(|why| words::said(&why)),
    };
    if let Err(why) = taken {
        return Some(format!("{why}."));
    }
    let is_new = spec.curves.iter().all(|curve| curve.column != column);
    let is_full = axis.side().is_some() && is_new && spec.curves.len() >= CURVES_MAX;
    is_full.then(|| format!("The plot has {CURVES_MAX} curves, the most it can have. Remove one first."))
}

/// What stands on `axis`: `gain (dB)`; `None` for a side without a curve.
fn standing(spec: &PlotSpec, columns: &Columns, axis: AxisName) -> Option<String> {
    let title = |name: &str| columns.find(name).and_then(|at| columns.get(at)).map_or_else(|_| name.to_owned(), Column::title);
    let Some(side) = axis.side() else {
        return Some(match &spec.across {
            Across::Rows => "rows in order".to_owned(),
            Across::Column(name) => sw_panels::shown_name(&title(name)),
        });
    };
    let titles: Vec<_> = spec.curves.iter().filter(|curve| curve.side == side).map(|curve| title(&curve.column)).collect();
    (!titles.is_empty()).then(|| sw_panels::shown_name(&titles.join(", ")))
}

/// The button of `axis`, which says what stands on it and opens its menu.
pub(super) fn axis(ui: &mut Ui, spec: &PlotSpec, columns: &Columns, axis: AxisName, changes: &mut Vec<Change>, more: MoreUi<'_>) {
    let name = match axis {
        AxisName::Left => "Left",
        AxisName::Right => "Right",
        AxisName::Bottom => "Across",
    };
    let text = format!("{name}: {}", standing(spec, columns, axis).as_deref().unwrap_or("no curve"));
    let button = ui.menu_button(text, |ui| {
        ui.set_min_width(WIDTH);
        if let Some(side) = axis.side() {
            curves_of(ui, spec, columns, side, changes, more);
        } else if choice(
            ui,
            spec.across == Across::Rows,
            "Rows in order",
            None,
            "Lays the rows side by side, one place each.",
        ) {
            changes.push(Change::Across(Across::Rows));
        }
        columns_of(ui, spec, columns, axis, changes);
        if let Some(side) = axis.side() {
            more(ui, More::Table(side), changes);
        }
        ui.separator();
        scale_of(ui, spec, axis, changes);
    });
    Tip::new(axis.title())
        .text("Opens its columns, its scale and its fit. A column's head can be dragged onto the axis too.")
        .show(button.response);
}

/// A line of a menu; whether it was clicked. One with a reason `off` is disabled and says it.
pub(super) fn choice(ui: &mut Ui, is_chosen: bool, name: &str, off: Option<String>, does: &str) -> bool {
    let line = ui.add_enabled(off.is_none(), Button::selectable(is_chosen, name));
    Tip::new(name).text(does).off_because(off).show(line).clicked()
}

/// A menu for each curve at `side`.
fn curves_of(ui: &mut Ui, spec: &PlotSpec, columns: &Columns, side: Side, changes: &mut Vec<Change>, more: MoreUi<'_>) {
    let mut is_empty = true;
    for (at, curve) in spec.curves.iter().enumerate().filter(|(_, curve)| curve.side == side) {
        is_empty = false;
        ui.menu_button(format!("Curve {}", sw_panels::shown_name(&curve.column)), |ui| {
            self::curve(ui, spec, columns, at, changes, more)
        });
    }
    if !is_empty {
        ui.separator();
    }
}

/// Every column of numbers, those `axis` does not take disabled with the reason.
fn columns_of(ui: &mut Ui, spec: &PlotSpec, columns: &Columns, axis: AxisName, changes: &mut Vec<Change>) {
    let numbers: Vec<&Column> = columns.iter().filter(|column| column.is_number()).collect();
    let height = ui.spacing().interact_size.y;
    ScrollArea::vertical().max_height(LIST).show_rows(ui, height, numbers.len(), |ui, shown| {
        for column in numbers.iter().skip(shown.start).take(shown.len()) {
            let stands = match axis.side() {
                None => spec.across == Across::Column(column.name.clone()),
                Some(side) => spec.curves.iter().any(|curve| curve.side == side && curve.column == column.name),
            };
            let does = match (axis.side(), stands) {
                (None, _) => "Lays this column across the plot.",
                (Some(_), true) => "It stands on this axis. Its curve's menu above moves or removes it.",
                (Some(_), false) => "Draws this column on this axis.",
            };
            let off = refusal(spec, columns, axis, &column.name);
            if choice(ui, stands, &sw_panels::shown_name(&column.title()), off, does) {
                changes.push(match axis.side() {
                    None => Change::Across(Across::Column(column.name.clone())),
                    Some(side) => Change::Stand(column.name.clone(), side),
                });
            }
        }
    });
}

/// Linear or log, and the fit.
fn scale_of(ui: &mut Ui, spec: &PlotSpec, axis: AxisName, changes: &mut Vec<Change>) {
    let look = axis.look(spec);
    if choice(ui, look.scale == Scale::Linear, "Linear", None, "The same distance for the same difference.") {
        changes.push(Change::Scale(axis, Scale::Linear));
    }
    let is_rows = axis == AxisName::Bottom && spec.across == Across::Rows;
    let off = is_rows.then(|| "rows in order have no log axis. Lay a column across first.".to_owned());
    if choice(
        ui,
        look.scale == Scale::Log,
        "Log",
        off,
        "The same distance for the same ratio. Values at or below 0 are left out.",
    ) {
        changes.push(Change::Scale(axis, Scale::Log));
    }
    ui.separator();
    let off = look.range.is_none().then(|| "the axis fits already. Zoom or pan it first.".to_owned());
    if choice(ui, false, "Fit", off, "Shows every value of this axis again.") {
        changes.push(Change::Range(axis, None));
    }
}

/// The menu of the curve `at`.
pub(super) fn curve(ui: &mut Ui, spec: &PlotSpec, columns: &Columns, at: usize, changes: &mut Vec<Change>, more: MoreUi<'_>) {
    let Some(curve) = spec.curves.get(at) else {
        return;
    };
    ui.set_min_width(WIDTH);
    for (drawn, name) in LOOKS {
        if choice(ui, curve.drawn == drawn, name, None, "Draws the curve so.") {
            changes.push(Change::Look(at, drawn));
        }
    }
    ui.separator();
    let (to, name, axis) = match other(curve.side) {
        Side::Left => (Side::Left, "Move to the left axis", AxisName::Left),
        Side::Right => (Side::Right, "Move to the right axis", AxisName::Right),
    };
    if choice(
        ui,
        false,
        name,
        refusal(spec, columns, axis, &curve.column),
        "Draws the curve against the other axis.",
    ) {
        changes.push(Change::Move(at, to));
    }
    let off = (spec.curves.len() < 2).then(|| "it is the only curve. Add another one first.".to_owned());
    if choice(ui, false, "Remove", off, "Takes the curve out of the plot. The table keeps its column.") {
        changes.push(Change::Remove(at));
    }
    more(ui, More::Curve(at), changes);
}
