//! The menus and the legend of what is beside the spec of a plot: curves of other tables, scales and shifts.

use super::edit::{Change, other};
use super::legend::curve_button;
use super::menu::{LOOKS, More, WIDTH, choice};
use super::{PlotView, chart};
use crate::kind::others::{free, under};
use egui::containers::menu::{MenuConfig, SubMenuButton};
use egui::{DragValue, PopupCloseBehavior, Ui};
use eventfull_dataset::{Column, Unit};
use eventfull_dataset_view::{Across, PlotSpec, Side};
use std::ops::{Range, RangeInclusive};
use sw_chart_tables::Listed;
use sw_panels::shown_name;
use sw_plot_curves::{ADDED_MAX, Added, Axes, Edit, Lift, Which, table_name, unit_of};
use sw_recipe_ui::{ListIn, TableFind, list_area};
use ve_theme::props::{hint, notice};
use ve_theme::{Tip, Tone};
use ww_si::Index;

pub(super) const ADD: &str = "Add a curve of another table";
pub(super) const ABOUT: &str = "Draws a column of another table of the project in this plot. Neither table changes.";
/// The scales that a field takes.
const FACTORS: RangeInclusive<f64> = 1e-9..=1e9;
/// How much of its value a field changes per point it is dragged.
const DRAG: f64 = 0.01;

/// A menu `name` in a menu; one with a reason `off` is disabled and says it.
fn sub(ui: &mut Ui, name: &str, off: Option<String>, does: &str, content: impl FnOnce(&mut Ui)) {
    let button = ui.add_enabled_ui(off.is_none(), |ui| ui.menu_button(name, content).response);
    Tip::new(name).text(does).off_because(off).show(button.inner);
}

/// A menu of tables `name` in a menu, as [sub]. A click into its field leaves it open, one on a column closes all.
fn tables_sub(ui: &mut Ui, name: &str, off: Option<String>, does: &str, content: impl FnOnce(&mut Ui)) {
    let config = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let button = ui.add_enabled_ui(off.is_none(), |ui| SubMenuButton::new(name).config(config).ui(ui, content).0);
    Tip::new(name).text(does).off_because(off).show(button.inner);
}

impl PlotView {
    /// Why no curve of another table can be added.
    pub(super) fn add_off(&self) -> Option<String> {
        if !self.overlays.is_empty() {
            Some("this plot draws several tables already.".to_owned())
        } else if self.beside.others.project().is_none() {
            Some("this table is not opened from the project in front. Open it on the Data page first.".to_owned())
        } else if self.beside.plan.curves().added().len() >= ADDED_MAX {
            Some(format!("the plot has {ADDED_MAX} curves of other tables, the most it can have. Remove one first."))
        } else {
            None
        }
    }

    /// A menu in a menu, called `name`: the tables whose columns can stand on the axis at `side`.
    pub(super) fn add_menu(
        &self,
        ui: &mut Ui,
        (spec, side): (&PlotSpec, Side),
        (name, does, off): (&str, &str, Option<String>),
        changes: &mut Vec<Change>,
    ) {
        tables_sub(ui, name, off, does, |ui| self.tables_menu(ui, spec, side, changes));
    }

    /// Why the curves of a family can't be lifted: each stands for all of its tables.
    pub(super) fn family_off(&self) -> Option<&'static str> {
        (!self.overlays.is_empty()).then_some("this plot draws several tables by the same columns.")
    }

    /// What the menus of the spec have beside it.
    pub(super) fn more(&self, ui: &mut Ui, spec: &PlotSpec, more: More, changes: &mut Vec<Change>) {
        match more {
            More::Table(side) => {
                ui.separator();
                self.add_menu(ui, (spec, side), (ADD, ABOUT, self.add_off()), changes);
            }
            More::Curve(at) => {
                let Some(name) = spec.curves.get(at).map(|curve| curve.column.clone()) else {
                    return;
                };
                let is_across = spec.across == Across::Column(name.clone());
                let across = is_across.then_some("the column lies across too, so its curve stays at its values.");
                let (off, unit) = (self.family_off().or(across), unit_of(self.table.source.columns(), &name));
                ui.separator();
                self.lift_menu(ui, Which::Own(name), &unit, off, changes);
            }
        }
    }

    /// The tables of the project, those that the axis at `side` does not take disabled with the reason.
    fn tables_menu(&self, ui: &mut Ui, spec: &PlotSpec, side: Side, changes: &mut Vec<Change>) {
        ui.set_min_width(WIDTH);
        changes.push(Change::Listing);
        let listing = match self.beside.others.listed() {
            None => return drop(hint(ui, "Reading\u{2026}")),
            Some(Err(why)) => return drop(notice(ui, Tone::Crit, sw_panels::shown(why))),
            Some(Ok(listing)) => listing,
        };
        let axes = self.beside.plan.axes(self.table.source.columns(), spec);
        let own: &str = &self.table.at.path.0;
        let tables = free(listing, |path| path != own, own);
        if !tables.is_empty() {
            let id = ui.scope_id().with("find");
            let mut find = ui.data(|data| data.get_temp::<TableFind>(id)).unwrap_or_default();
            let line = |ui: &mut Ui, table: &&Listed| {
                let off = axes.refuses_table(side, &table.columns);
                let name = shown_name(table_name(&table.path));
                let button = ui.add_enabled_ui(off.is_none(), |ui| {
                    // a click on a column closes the menus
                    let menu = SubMenuButton::new(name.as_str()).config(MenuConfig::new());
                    menu.ui(ui, |ui| self.columns_menu(ui, (&axes, spec, side), table, changes)).0
                });
                Tip::new(name.as_str()).text("Opens its columns.").off_because(off).show(button.inner);
            };
            find.ui(ui, ListIn::SubMenu, &tables, |table| &table.path, line);
            ui.data_mut(|data| data.insert_temp(id, find));
        }
        under(ui, &tables, listing.1);
    }

    /// The columns of `table`, for the axis at `side`.
    fn columns_menu(&self, ui: &mut Ui, (axes, spec, side): (&Axes, &PlotSpec, Side), table: &Listed, changes: &mut Vec<Change>) {
        ui.set_min_width(WIDTH);
        list_area(ui, ListIn::SubMenu).show(ui, |ui| {
            for column in table.columns.iter().filter(|column| column.is_number()) {
                let is_there = self.beside.plan.curves().has(&table.path, &column.name);
                let there = is_there.then(|| "It is in the plot already.".to_owned());
                let off = there.or_else(|| axes.refuses_column(side, column));
                if choice(ui, is_there, &shown_name(&column.title()), off, "Draws this column on this axis.") {
                    changes.push(Change::Beside(Edit::Add(Added {
                        table: table.path.clone(),
                        column: column.name.clone(),
                        across: None,
                        side,
                        drawn: spec.curves.first().map(|curve| curve.drawn).unwrap_or_default(),
                        is_hidden: false,
                        lift: Lift::NONE,
                    })));
                }
            }
        });
    }

    /// The scale and the shift of the curve `which`, of a column in `unit`.
    fn lift_menu(&self, ui: &mut Ui, which: Which, unit: &Unit, off: Option<&str>, changes: &mut Vec<Change>) {
        const NAME: &str = "Scale and shift";
        let lift = self.beside.plan.curves().lift(&which);
        let (mut factor, mut shift) = (lift.factor(), lift.shift());
        // a click into a field is no choice
        let config = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let button = ui.add_enabled_ui(off.is_none(), |ui| {
            let menu = SubMenuButton::new(NAME).config(config).ui(ui, |ui| {
                let scale = DragValue::new(&mut factor).speed(lift.factor() * DRAG).range(FACTORS).prefix("x ");
                field(ui, "Scale", scale, "What each value is multiplied by before it is drawn.");
                let moved = DragValue::new(&mut shift).speed(lift.shift().abs().max(1.0) * DRAG);
                let moved = moved.suffix(format!(" {}", shown_name(unit.symbol())));
                field(ui, "Shift", moved, "What is added then, in the unit of the column.");
            });
            menu.0
        });
        let does = "For the looks alone: the table keeps its values, and the card shows them.";
        Tip::new(NAME).text(does).off_because(off).show(button.inner);
        if let Some(lift) = Lift::new(factor, shift).filter(|now| *now != lift) {
            changes.push(Change::Beside(Edit::Lift(which, lift)));
        }
    }

    /// What the legend calls the curve `at` of `spec`, with its scale and its shift.
    pub(super) fn own_name(&self, spec: &PlotSpec, at: usize) -> String {
        let Some(curve) = spec.curves.get(at) else {
            return String::new();
        };
        let lift = self.beside.plan.curves().lift(&Which::Own(curve.column.clone()));
        shown_name(&lift.name(&curve.column, &unit_of(self.table.source.columns(), &curve.column)))
    }

    /// What the legend calls the curve `added` at `place`, with its scale, its shift, and why it is not drawn.
    pub(super) fn added_name(&self, place: usize, added: &Added) -> String {
        let (state, _) = self.beside.plan.standing(place).said();
        format!("{}{state}", shown_name(&added.lift.name(&added.name(), &self.beside.unit_of(added))))
    }

    /// The curves `shown` of the legend: those of the spec, then those added, also the ones that are not drawn.
    pub(super) fn beside_legend(&self, ui: &mut Ui, spec: &PlotSpec, shown: Range<usize>, changes: &mut Vec<Change>) {
        let own = spec.curves.len();
        for index in shown {
            let item = |ui: &mut Ui| {
                ve_chart_ui::swatch(ui, &chart::look(Index::new(index as u64)));
                if index < own {
                    let name = self.own_name(spec, index);
                    let button = curve_button(ui, &name, |ui| self.own_menu(ui, spec, index, changes));
                    let does = "Opens how the curve is drawn, its axis, its scale and shift, and Remove.";
                    Tip::new(name.as_str()).text(does).show(button);
                } else if let Some(place) = index.checked_sub(own) {
                    self.added_item(ui, spec, place, changes);
                }
            };
            ui.push_id(("plot-curve", index), |ui| ui.horizontal(item));
        }
    }

    /// The curve added at `place` in the legend.
    fn added_item(&self, ui: &mut Ui, spec: &PlotSpec, place: usize, changes: &mut Vec<Change>) {
        let Some(added) = self.beside.plan.curves().added().get(place) else {
            return;
        };
        let unit = self.beside.unit_of(added);
        let (_, why) = self.beside.plan.standing(place).said();
        let name = self.added_name(place, added);
        let button = curve_button(ui, &name, |ui| self.added_menu(ui, spec, (place, added, &unit), changes));
        let does = why.unwrap_or("Opens how the curve is drawn, what lies across, its scale and shift, Hide and Remove.");
        Tip::new(name.as_str()).text(does).show(button);
    }

    /// The menu of the curve added at `place`.
    fn added_menu(&self, ui: &mut Ui, spec: &PlotSpec, (place, added, unit): (usize, &Added, &Unit), changes: &mut Vec<Change>) {
        ui.set_min_width(WIDTH);
        let mut now = added.clone();
        for (drawn, name) in LOOKS {
            if choice(ui, added.drawn == drawn, name, None, "Draws the curve so.") {
                now.drawn = drawn;
            }
        }
        ui.separator();
        let axes = self.beside.plan.axes(self.table.source.columns(), spec);
        let column = Column::number(&added.column, unit.symbol());
        let (side, name) = match other(added.side) {
            Side::Left => (Side::Left, "Move to the left axis"),
            Side::Right => (Side::Right, "Move to the right axis"),
        };
        if choice(ui, false, name, axes.refuses_column(side, &column), "Draws the curve against the other axis.") {
            now.side = side;
        }
        self.across_menu(ui, &axes, (place, added), &mut now);
        self.lift_menu(ui, Which::Added(place), unit, None, changes);
        ui.separator();
        let (name, does) = if added.is_hidden {
            ("Show", "Draws the curve again.")
        } else {
            ("Hide", "Leaves the curve out until it is shown again. The legend keeps it.")
        };
        if choice(ui, false, name, None, does) {
            now.is_hidden = !added.is_hidden;
        }
        if choice(ui, false, "Remove", None, "Takes the curve out of the plot. Its table stays as it is.") {
            changes.push(Change::Beside(Edit::Remove(place)));
        } else if now != *added {
            changes.push(Change::Beside(Edit::Change(place, now)));
        }
    }

    /// Which column of its table lies across for the curve `added`, at `place`.
    fn across_menu(&self, ui: &mut Ui, axes: &Axes, (place, added): (usize, &Added), now: &mut Added) {
        let table = self.beside.opened(added);
        let columns: Vec<Column> = table.map(|table| table.columns().iter().cloned().collect()).unwrap_or_default();
        let is_free = axes.takes_across(&columns).next().is_none();
        let off = is_free.then(|| "the rows lie across, or no column of its table goes with what does.".to_owned());
        let lies = added.across.as_deref().or_else(|| self.beside.plan.across_of(place));
        sub(ui, "Column across", off, "Which column of its table lies across.", |ui| {
            ui.set_min_width(WIDTH);
            if choice(
                ui,
                added.across.is_none(),
                "As proposed",
                None,
                "The one that its unit, its role and its name propose.",
            ) {
                now.across = None;
            }
            for column in axes.takes_across(&columns) {
                if choice(
                    ui,
                    lies == Some(column.name.as_str()),
                    &shown_name(&column.title()),
                    None,
                    "Lays this column across.",
                ) {
                    now.across = Some(column.name.clone());
                }
            }
        });
    }
}

/// A field with its name before it.
fn field(ui: &mut Ui, name: &str, value: DragValue<'_>, does: &str) {
    let row = ui.horizontal(|ui| {
        let label = ui.label(name);
        // a number half typed moves nothing
        ui.add(value.max_decimals(6).update_while_editing(false)).labelled_by(label.id)
    });
    Tip::new(name).text(does).show(row.inner);
}
