//! The parts of the file as a list: which are taken in, and under which names.

use super::super::controls::{Field, cell, row_height};
use super::detail::table_of;
use super::holds::{Change, Holds, off};
use super::words::{counted, length, sentence};
use egui::{Button, Checkbox, ScrollArea, Ui, WidgetInfo, WidgetType};
use eventfull_reader_api::{PartOwned, PartShapeOwned};
use eventfull_table_api::NoteLevel;
use std::collections::BTreeSet;
use sw_api_types::{DATA_PATH_MAX, DataRoot};
use sw_data_api::CONDITIONS_MAX;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_si::Count;
use ww_si::units::Item;

/// How many parts are in view at once.
const PARTS_IN_VIEW: usize = 7;
/// Widths of the cells of a part, in points.
const TAKE_WIDTH: f32 = 24.0;
const NAME_WIDTH: f32 = 210.0;
const SIZE_WIDTH_PT: f32 = 150.0;
const TARGET_WIDTH: f32 = 270.0;

/// What a part is called where it has no name of its own: by what it is and its place.
pub(super) fn place_name(part: &PartOwned, at: usize) -> String {
    let kind = match part.shape {
        PartShapeOwned::Table { .. } => "table",
        PartShapeOwned::Grid { .. } => "grid",
        PartShapeOwned::Unknown(_) => "part",
    };
    format!("{kind} {}", at.saturating_add(1))
}

/// How large a part is, in short.
fn size(part: &PartOwned) -> String {
    match &part.shape {
        PartShapeOwned::Table { columns, rows } => {
            let columns = counted(length(columns), "column");
            let rows = rows.map_or_else(|| "rows not counted".to_owned(), |rows| counted(rows, "row"));
            format!("{columns}, {rows}")
        }
        PartShapeOwned::Grid { axes, .. } => {
            if axes.len() == 1 {
                "a grid of 1 axis".to_owned()
            } else {
                format!("a grid of {} axes", axes.len())
            }
        }
        PartShapeOwned::Unknown(_) => "of an unknown kind".to_owned(),
    }
}

/// Draws the parts. What the person asked for.
pub(super) fn show(ui: &mut Ui, holds: &mut Holds) -> Option<Change> {
    let mut change = None;
    head(ui, holds, &mut change);
    let height = row_height(ui);
    let gap = Tokens::of_ui(ui).space.xs;
    let mut area = ScrollArea::vertical()
        .id_salt("sw_import_ui.parts")
        .max_height((height + gap) * PARTS_IN_VIEW as f32);
    if let Some(at) = holds.go_to.take() {
        area = area.vertical_scroll_offset((height + gap) * at as f32);
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = gap;
        area.show_rows(ui, height, holds.parts().len(), |ui, seen| {
            for at in seen {
                ui.horizontal(|ui| row(ui, holds, at, &mut change));
            }
        });
    });
    if let Some((at, why)) = holds.problem_at().and_then(|at| Some((at, holds.problem_of(at)?))) {
        let place = at.saturating_add(1);
        notice(ui, Tone::Warn, format!("Table {place}: {why}."));
        let go = ActionButton::new(format!("Go to table {place}"), "Shows it in the list");
        if ui.add(go).clicked() {
            change = Some(Change::GoTo(at));
        }
    }
    change
}

/// Says what the tables taken lack, also those whose columns and notes are not shown. The person added `added` conditions.
pub(super) fn warnings_ui(ui: &mut Ui, holds: &Holds, added: Count<Item, u64>) {
    let notes = holds.looked.found.notes.iter().filter(|note| note.level == NoteLevel::Failed);
    let failed: BTreeSet<usize> = notes.filter_map(|note| table_of(note.place)).collect();
    // the notes of the one shown stand below
    let failed: Vec<usize> = failed.into_iter().filter(|at| *at != holds.shown && holds.is_taken(*at)).collect();
    if !failed.is_empty() {
        let tables = if failed.len() == 1 { "table" } else { "tables" };
        let places: Vec<String> = failed.iter().map(|at| at.saturating_add(1).to_string()).collect();
        let places = places.join(", ");
        notice(
            ui,
            Tone::Crit,
            format!("The reader failed at something in {tables} {places}. A click on a name shows the notes."),
        );
    }
    let left_out = holds.cut(added).into_iter().map(|(at, count)| format!("{count} in table {}", at.saturating_add(1)));
    let left_out: Vec<String> = left_out.collect();
    if !left_out.is_empty() {
        let left_out = left_out.join(", ");
        notice(
            ui,
            Tone::Warn,
            format!("A table keeps at most {CONDITIONS_MAX} conditions. Left out, the last of the file: {left_out}."),
        );
    }
}

/// How many tables are taken, and the buttons that take all or none.
fn head(ui: &mut Ui, holds: &Holds, change: &mut Option<Change>) {
    let (tables, taken) = holds.tables();
    let parts = holds.parts().len();
    if parts == 0 {
        notice(ui, Tone::Warn, "The reader found nothing in this file that could be taken in.");
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let heading = ui.strong(format!("The file holds {}", counted(length(holds.parts()), "part")));
        Tip::new("Parts").text("Tables and grids. Click a name to see what is in it").show(heading);
        ui.muted_label(format!("{taken} of {} taken", counted(tables as u64, "table")));
        let none = (tables == 0).then_some("There is no table to take");
        let all = ActionButton::new("Take all", "Takes every table")
            .disabled_because(none.or((taken == tables).then_some("Every table is taken")));
        if ui.add(all).clicked() {
            *change = Some(Change::TakeAll(true));
        }
        let all_off = ActionButton::new("Take none", "Takes no table, to pick a few")
            .disabled_because(none.or((taken == 0).then_some("No table is taken")));
        if ui.add(all_off).clicked() {
            *change = Some(Change::TakeAll(false));
        }
    });
}

/// One part: whether it is taken, its name, its size, and its name in the project.
fn row(ui: &mut Ui, holds: &Holds, at: usize, change: &mut Option<Change>) {
    let Some(part) = holds.parts().get(at) else {
        return;
    };
    let place = place_name(part, at);
    let why_off = off(part);
    cell(ui, TAKE_WIDTH, |ui| {
        let mut is_taken = holds.is_taken(at);
        let check = ui.add_enabled(why_off.is_none(), Checkbox::new(&mut is_taken, ""));
        let label = format!("Take {place}");
        check.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, check.enabled(), is_taken, &label));
        if check.changed() {
            *change = Some(Change::Take(at, is_taken));
        }
        Tip::new(label.as_str())
            .text("On, it becomes a table of the project")
            .off_because(why_off)
            .show(check);
    });
    cell(ui, NAME_WIDTH, |ui| {
        let name = sw_panels::shown_name(&part.name);
        let text = if name.is_empty() { place.clone() } else { name };
        let is_shown = holds.shown == at;
        let button = ui.add(Button::selectable(is_shown, text.as_str()).truncate());
        let label = format!("Show {place}: {text}");
        button.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, is_shown, &label));
        if button.clicked() {
            *change = Some(Change::Show(at));
        }
        let whole = if part.name.is_empty() { text } else { sentence(&part.name) };
        Tip::new(whole).text("Its name in the file. A click shows its columns and first rows").show(button);
    });
    cell(ui, SIZE_WIDTH_PT, |ui| {
        let size = size(part);
        let label = ui.add(egui::Label::new(size.as_str()).truncate());
        Tip::new(size).text("What the reader says it has").show(label);
    });
    if let Some(why) = why_off {
        let label = ui.add(egui::Label::new("can't be taken in yet").truncate());
        Tip::new("Not taken").text(why).show(label);
        return;
    }
    let prefix = ui.muted_label(DataRoot::Data.prefix());
    Tip::new(DataRoot::Data.prefix()).text("Tables lie under data/").show(prefix);
    let field = Field {
        id: ("sw_import_ui.part", at),
        label: format!("Name of {place} in the project"),
        hint: "efficiency",
        about: "Its name in the project. A / makes a folder: sweeps/efficiency",
        width: TARGET_WIDTH,
        bytes_max: DATA_PATH_MAX,
        off: (!holds.is_taken(at)).then_some("It is not taken"),
    };
    if let Some(typed) = field.show(ui, holds.name(at)) {
        *change = Some(Change::Name(at, typed));
    }
}
