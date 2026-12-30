//! The rows in view as the table widget takes them, and what their cells show.

use super::columns::{OUTSIDE, ROW, index};
use super::form::whole_shown;
use super::pages::Pages;
use crate::limits::Checked;
use crate::picked::Picked;
use egui::{CornerRadius, Label, Rect, RichText, Role, Ui, WidgetInfo, vec2};
use egui_tabular::{Capabilities, CellLevel, CellUi, ColumnInfo, ColumnUid, Revision, RowCells, RowUid, TableModel};
use eventfull_dataset::{Cell, ColumnIndex, RowIndex};
use std::ops::Range;
use ve_theme::Tokens;

/// The rows in view. The table widget goes through every row it is given whenever one is added, so it is never given
/// more than those.
pub(super) struct Body<'a> {
    pub(super) heads: &'a [(ColumnUid, ColumnInfo)],
    pub(super) rows: Range<RowIndex>,
    /// How often the rows in view have changed.
    pub(super) changes: u64,
}

impl TableModel for Body<'_> {
    fn revision(&self) -> Revision {
        Revision { rows: self.changes, ..Revision::default() }
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::NONE
    }

    fn columns(&self) -> impl Iterator<Item = ColumnUid> {
        self.heads.iter().map(|(uid, _)| *uid)
    }

    fn column(&self, col: ColumnUid) -> Option<&ColumnInfo> {
        self.heads.iter().find(|(uid, _)| *uid == col).map(|(_, info)| info)
    }

    fn rows(&self) -> impl Iterator<Item = RowUid> {
        (self.rows.start.get()..self.rows.end.get()).map(RowUid)
    }

    fn row_count(&self) -> usize {
        usize::try_from(self.rows.end.get().saturating_sub(self.rows.start.get())).unwrap_or(usize::MAX)
    }
}

/// What the cells show.
pub(super) struct Cells<'a> {
    pub(super) pages: &'a Pages,
    pub(super) checked: &'a Checked,
    pub(super) picked: &'a Picked,
}

impl CellUi<Body<'_>> for Cells<'_> {
    fn show_row(&mut self, _body: &mut Body<'_>, row: RowUid, cells: &mut RowCells<'_>) {
        let row = RowIndex::new(row.0);
        let is_picked = self.picked.has_row(row);
        for &uid in cells.columns() {
            if is_picked {
                cells.cell(uid, |ui| picked_ground(ui, uid == ROW));
            }
            match index(uid) {
                Some(column) => self.cell((uid, column), row, cells),
                None => self.number(row, is_picked, cells),
            }
        }
    }
}

impl Cells<'_> {
    /// The number of `row`, 1 the first, with a word where it is outside a limit.
    fn number(&self, row: RowIndex, is_picked: bool, cells: &mut RowCells<'_>) {
        let outside = self.checked.why_outside(row);
        let number = row.get().saturating_add(1);
        // The word keeps its room in every row, so that the numbers stand under each other.
        let shown = if outside.is_some() {
            format!("{OUTSIDE} {number}")
        } else {
            number.to_string()
        };
        let picked = if is_picked { ", picked" } else { "" };
        let word = if outside.is_some() { format!(", {OUTSIDE}") } else { String::new() };
        let name = format!("row {number}{picked}{word}");
        cells.cell(ROW, |ui| {
            let ink = if outside.is_some() {
                ui.visuals().warn_fg_color
            } else {
                ui.visuals().weak_text_color()
            };
            let text = RichText::new(shown).monospace().color(ink);
            let text = if is_picked { text.strong() } else { text };
            let label = ui.add(Label::new(text));
            label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &name));
        });
        if let Some(why) = outside {
            cells.level(ROW, CellLevel::Warning);
            cells.tooltip(ROW, format!("Outside a limit: {}", whole_shown(Cell::Text(&why))));
        }
    }

    /// The cell of `column` in `row`, or a mark as wide as the column's cells while it is not read.
    fn cell(&self, (uid, column): (ColumnUid, ColumnIndex), row: RowIndex, cells: &mut RowCells<'_>) {
        let form = self.pages.form(column);
        let Some(cell) = self.pages.cell(column, row) else {
            cells.cell(uid, |ui| weak(ui, form.placeholder()));
            return;
        };
        let text = form.text(cell);
        let is_hovered = cells.cell(uid, |ui| {
            // The clip is the cell as it shows; its text may be longer.
            let is_hovered = ui.rect_contains_pointer(ui.clip_rect());
            match cell {
                Cell::Missing => weak(ui, text),
                Cell::Text(_) => {
                    ui.add(Label::new(text));
                }
                _ => {
                    ui.add(Label::new(RichText::new(text).monospace()));
                }
            }
            is_hovered
        });
        if is_hovered == Some(true) {
            cells.tooltip(uid, whole_shown(cell));
        }
    }
}

/// The ground of a cell in a picked row, with a bar at the row's start.
fn picked_ground(ui: &Ui, is_start: bool) {
    let tokens = Tokens::of_ui(ui);
    let cell = ui.clip_rect();
    ui.painter().rect_filled(cell, CornerRadius::ZERO, tokens.colors.selection);
    if is_start {
        let bar = Rect::from_min_size(cell.min, vec2(tokens.stroke.thick, cell.height()));
        ui.painter().rect_filled(bar, CornerRadius::ZERO, tokens.colors.focus);
    }
}

/// `text` as what is no value.
fn weak(ui: &mut Ui, text: String) {
    let ink = ui.visuals().weak_text_color();
    ui.add(Label::new(RichText::new(text).monospace().color(ink)));
}
