//! The tables of each input of a step, to add and to take out, and which of their columns go in.

use super::columns::{Picked, refusal};
use super::run::About;
use super::tables::TableId;
use super::{StepView, StepWish};
use egui::{Button, ScrollArea, Ui};
use eventfull_dataset::{Column, ColumnIndex, Columns};
use eventfull_step_api::{InputInfoOwned, NeedOwned};
use std::sync::Arc;
use sw_api::sw_api_types::DataPathOwned;
use sw_plot_ui::OpenTable;
use sw_recipe_ui::{TableMenu, add_table, listed};
use ve_theme::icons::ph;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// The narrowest a menu of columns is, in points.
const MENU_WIDTH: f32 = 220.0;
/// The highest a menu of columns gets before it scrolls, in points.
const MENU_HEIGHT: f32 = 240.0;

/// What a person does with the tables of an input.
enum Did {
    TakeOut(TableId),
    Add(DataPathOwned),
}

impl StepView {
    /// The tables of each input with their columns. The table of the project that a person adds, out of `menu`.
    pub(super) fn inputs(&mut self, ui: &mut Ui, mut menu: Option<&mut TableMenu>) -> Option<StepWish> {
        let subject = Arc::clone(&self.subject);
        let mut did = None;
        for (input, info) in (0u16..).zip(&subject.info.inputs) {
            let menu = menu.as_deref_mut();
            let done = ui.push_id(("step-input", input), |ui| self.input_ui(ui, (input, info), menu)).inner;
            did = did.or(done.map(|done| (input, done)));
        }
        match did? {
            (input, Did::Add(path)) => Some(StepWish::Add { input, path }),
            (input, Did::TakeOut(table)) => {
                self.choice.take_out(usize::from(input), table);
                self.take_tables(self.subject.tables.clone());
                None
            }
        }
    }

    /// One input: its tables, those that do not fit by name before all others, and the menu that adds one.
    fn input_ui(&mut self, ui: &mut Ui, (input, info): (u16, &InputInfoOwned), menu: Option<&mut TableMenu>) -> Option<Did> {
        let (subject, at) = (Arc::clone(&self.subject), usize::from(input));
        let label = sw_panels::shown_name(&info.label);
        if !self.used_ui(ui, info, at, &label) {
            return None;
        }
        for (tone, text) in self.told(input, info) {
            notice(ui, tone, text);
        }
        let tables: Vec<TableId> = self.choice.0.get(at)?.tables.iter().map(|picked| picked.table).collect();
        let off = self.choice.off_to_take_out();
        let mut did = None;
        listed(ui, "tables", &tables, |ui, id| {
            let Some(table) = subject.tables.get(*id) else { return };
            ui.push_id(("step-table", id.0), |ui| {
                if table_row(ui, &label, table, off) {
                    did = Some(Did::TakeOut(*id));
                }
                if subject.tables.all().len() == 1 {
                    self.columns_ui(ui, (input, info), (*id, table));
                    return;
                }
                let title = format!("Columns of {}", table.name());
                let (header, _) = ve_basics::fold_rest(ui, "step-columns", title.as_str(), |ui| {
                    self.columns_ui(ui, (input, info), (*id, table));
                });
                Tip::new(title).text("Opens or closes the columns of the table that go in.").show(header);
            });
        });
        let off = self.choice.off_to_add(info, at);
        let has = |path: &DataPathOwned| tables.iter().any(|id| subject.tables.get(*id).is_some_and(|table| table.at.path == *path));
        let off = off.or_else(|| menu.is_none().then(|| "the step is not on a project here.".to_owned()));
        let help = "Opens the tables of the project. The one chosen goes into the step, with the columns that suit best.";
        let added = add_table(ui, &format!("Add a table to {label}"), help, off, |ui| {
            let off = |path: &DataPathOwned| has(path).then_some("the step has it already.");
            menu.and_then(|menu| menu.ui(ui, "Takes this table into the step.", off))
        });
        added.map(Did::Add).or(did)
    }

    /// The name of an input, with a check where the step can do without it. Whether it is used.
    fn used_ui(&mut self, ui: &mut Ui, info: &InputInfoOwned, at: usize, label: &str) -> bool {
        let Some(picks) = self.choice.0.get_mut(at) else {
            return false;
        };
        if info.tables_min > 0 {
            ui.strong(label);
            return true;
        }
        let check = ui.check(&mut picks.is_used, label);
        Tip::new(label).text("The step can do without it.").show(check);
        picks.is_used
    }

    /// What is wrong with the tables of an input. One of several tables is named, and none hides another.
    fn told(&self, input: u16, info: &InputInfoOwned) -> Vec<(Tone, String)> {
        let tables = &self.subject.tables;
        let is_alone = tables.all().len() == 1;
        let picks = self.choice.0.get(usize::from(input));
        let mut told = Vec::new();
        for picked in picks.map_or(&[][..], |picks| picks.tables.as_slice()) {
            let table = picked.table;
            let refused = self.fault_at(&About::Table { input, table });
            if is_alone {
                told.extend(refused.map(|why| (Tone::Crit, why.to_owned())));
                continue;
            }
            let name = tables.name(table);
            told.extend(self.choice.why_not(info, picked, tables).map(|why| (Tone::Warn, why)));
            let off = self.layers.off.iter().find(|(id, _)| *id == table);
            told.extend(off.map(|(_, why)| (Tone::Warn, format!("{name}: {why}"))));
            told.extend(refused.map(|why| (Tone::Crit, format!("{name}: {why}"))));
            for (need, info) in (0u16..).zip(&info.needs) {
                if let Some(why) = self.fault_at(&About::Need { input, table, need }) {
                    told.push((Tone::Crit, format!("{name}, {}: {why}", sw_panels::shown_name(&info.label))));
                }
            }
        }
        told
    }

    /// The columns of `table` for each need of an input. Where it is the only table, a refused column has the reason under it.
    fn columns_ui(&mut self, ui: &mut Ui, (input, info): (u16, &InputInfoOwned), (id, table): (TableId, &OpenTable)) {
        let is_alone = self.subject.tables.all().len() == 1;
        for ((need, info), at) in (0u16..).zip(&info.needs).zip(0usize..) {
            let picks = self.choice.0.get_mut(usize::from(input));
            let picked = picks.and_then(|picks| picks.tables.iter_mut().find(|picked| picked.table == id));
            if let Some(Picked { needs, .. }) = picked {
                let used: Vec<ColumnIndex> = needs.iter().flatten().copied().collect();
                if let Some(picked) = needs.get_mut(at) {
                    ui.push_id(("step-need", at), |ui| need_ui(ui, info, table.source.columns(), picked, &used));
                }
            }
            let why = self.fault_at(&About::Need { input, table: id, need }).filter(|_| is_alone);
            if let Some(why) = why {
                notice(ui, Tone::Crit, why);
            }
        }
    }
}

/// The name of `table` with the button that takes it out of the input `label`, `off` with a reason. Whether that was clicked.
fn table_row(ui: &mut Ui, label: &str, table: &OpenTable, off: Option<&'static str>) -> bool {
    let name = table.name();
    ui.horizontal_wrapped(|ui| {
        let line = ui.label(name.as_str());
        let rows = format!("{} rows", table.source.row_count().get());
        Tip::new(sw_panels::shown(&table.at.path.0)).value(rows).text("A table that goes in.").show(line);
        let help = "Takes the table out of the step. It stays in the project.";
        let out = ActionButton::icon(ph::X, format!("Take {name} out of {label}"), help);
        ui.add(out.disabled_because(off)).clicked()
    })
    .inner
}

/// The columns of a need, a menu each, and one more where the need takes it.
fn need_ui(ui: &mut Ui, need: &NeedOwned, columns: &Columns, picked: &mut Vec<ColumnIndex>, used: &[ColumnIndex]) {
    let has_room = picked.len() < usize::from(need.columns_max);
    let slots: Vec<usize> = (0..picked.len() + usize::from(has_room)).collect();
    let mut chosen = None;
    listed(ui, "columns", &slots, |ui, slot| {
        let menu = Menu {
            need,
            columns,
            used,
            now: picked.get(*slot).copied(),
            is_first: *slot == 0,
        };
        let can_go = picked.len() > usize::from(need.columns_min);
        if let Some(choice) = ui.push_id(("step-column", *slot), |ui| menu.ui(ui, can_go)).inner {
            chosen = Some((*slot, choice));
        }
    });
    let Some((slot, choice)) = chosen else { return };
    match choice {
        Some(column) => match picked.get_mut(slot) {
            Some(picked) => *picked = column,
            None => picked.push(column),
        },
        None if slot < picked.len() => {
            picked.remove(slot);
        }
        None => {}
    }
}

/// The menu of one column of a need.
struct Menu<'a> {
    need: &'a NeedOwned,
    columns: &'a Columns,
    /// The columns the input has already.
    used: &'a [ColumnIndex],
    now: Option<ColumnIndex>,
    is_first: bool,
}

impl Menu<'_> {
    /// The button and its menu. The column chosen, or `Some(None)` where the need is to do without; `can_go` says whether it
    /// may.
    fn ui(&self, ui: &mut Ui, can_go: bool) -> Option<Option<ColumnIndex>> {
        let need = sw_panels::shown_name(&self.need.label);
        let now = self.now.and_then(|at| self.columns.get(at).ok()).map(Column::title);
        let text = match &now {
            Some(title) => format!("{need}: {}", sw_panels::shown_name(title)),
            None if self.is_first => format!("{need}: none"),
            None => format!("{need}: one more"),
        };
        let mut chosen = None;
        let button = ui.menu_button(text, |ui| {
            ui.set_min_width(MENU_WIDTH);
            let off = if self.now.is_none() {
                Some("no column is chosen here.")
            } else {
                (!can_go).then_some("the step needs it.")
            };
            let none = ui.add_enabled(off.is_none(), Button::new("None"));
            if Tip::new("None").text("Leaves the column out.").off_because(off).show(none).clicked() {
                chosen = Some(None);
                ui.close();
            }
            ui.separator();
            if let Some(column) = self.list(ui) {
                chosen = Some(Some(column));
                ui.close();
            }
        });
        Tip::new(need)
            .text("Opens the columns of the table. The step takes the one chosen for this.")
            .show(button.response);
        chosen
    }

    /// Every column of the table; the one that was clicked.
    fn list(&self, ui: &mut Ui) -> Option<ColumnIndex> {
        let places = self.columns.places();
        let row = ui.spacing().interact_size.y;
        let mut chosen = None;
        ScrollArea::vertical().max_height(MENU_HEIGHT).show_rows(ui, row, places.len(), |ui, rows| {
            for at in places.get(rows).unwrap_or_default() {
                let Ok(column) = self.columns.get(*at) else {
                    continue;
                };
                let is_now = self.now == Some(*at);
                let off = refusal(column, self.need.kind, self.used.contains(at) && !is_now);
                let title = sw_panels::shown_name(&column.title());
                let button = ui.add_enabled(off.is_none(), Button::selectable(is_now, title.as_str()));
                if Tip::new(title).text("Takes this column.").off_because(off).show(button).clicked() {
                    chosen = Some(*at);
                }
            }
        });
        chosen
    }
}
