//! The foot of the rows: how many there are, what is outside and picked, and the columns that fold away.

use super::columns::Heads;
use super::form::whole_shown;
use super::{RowsView, pick};
use crate::picked::Picked;
use egui::{Popup, PopupCloseBehavior, ScrollArea, Ui};
use eventfull_dataset::{Cell, RowCount, TableState};
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// Why what needs picked rows is off.
const NONE_PICKED: &str = "No row is picked. Click a row, or drag a box in the plot.";

/// `1 row`, `1 000 000 rows`.
pub(super) fn rows_words(rows: RowCount) -> String {
    let digits = rows.get().to_string();
    let mut words = String::with_capacity(digits.len() * 2);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            words.push(' ');
        }
        words.push(digit);
    }
    words + if rows.get() == 1 { " row" } else { " rows" }
}

impl RowsView {
    /// The foot in the room `ui` has.
    pub(super) fn foot(&mut self, ui: &mut Ui, (count, state): (RowCount, TableState), picked: &Picked) {
        if let Some(why) = self.pages.failure(&self.scroll.rows()) {
            notice(ui, Tone::Crit, why);
            if ui.add(ActionButton::new("Read again", "Reads the rows again that could not be read.")).clicked() {
                self.pages.retry();
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(rows_words(count));
            state_words(ui, state);
            if let Some(words) = self.checked.words() {
                let ink = ui.visuals().warn_fg_color;
                let label = ui.colored_label(ink, whole_shown(Cell::Text(&words)));
                Tip::new("Rows outside a limit").text("They have the word outside beside their number.").show(label);
            }
            self.picks(ui, picked);
            columns_button(ui, &mut self.heads);
            match self.copying.said() {
                Some(Ok(said)) => {
                    ui.muted_label(said);
                }
                Some(Err(why)) => {
                    ui.colored_label(ui.visuals().error_fg_color, why);
                }
                None => {}
            }
        });
    }

    /// How many rows are picked, and what can be done with them.
    fn picks(&mut self, ui: &mut Ui, picked: &Picked) {
        let rows = pick::count(picked);
        let is_none = rows == RowCount::new(0);
        if !is_none {
            ui.label(format!("{} picked", rows_words(rows)));
        }
        let does = "Scrolls to the first picked row, and on to the next stretch.";
        let go = ActionButton::new("Go to the picked rows", does);
        if ui.add(go.disabled_because(is_none.then_some(NONE_PICKED))).clicked()
            && let Some(row) = self.hand.next_stretch(picked)
        {
            self.scroll.show(row);
        }
        let does = "Copies the picked rows with their heads, as text with tabs for a spreadsheet.";
        let copy = ActionButton::new("Copy", does);
        let key = ui.ctx().format_shortcut(&super::COPY_KEY);
        if ui.add(copy.key(key).disabled_because(is_none.then_some(NONE_PICKED))).clicked() {
            self.copying.ask(&self.table, self.heads.copied(), picked);
        }
    }
}

/// Whether more rows may come, or should have.
fn state_words(ui: &mut Ui, state: TableState) {
    match state {
        TableState::Growing => {
            let label = ui.muted_label("still written");
            let text = "New rows come at the end. The view follows them while it is at the end.";
            Tip::new("Still written").text(text).show(label);
        }
        TableState::Finished => {}
        TableState::EndedEarly => {
            let label = ui.colored_label(ui.visuals().warn_fg_color, "ended early");
            let text = "Whoever wrote the table went away in the middle. The rows until then are here.";
            Tip::new("Ended early").text(text).show(label);
        }
    }
}

/// The one button for the columns that are not shown. It names how many, and opens a list of all to show and hide them.
fn columns_button(ui: &mut Ui, heads: &mut Heads) {
    let all = heads.ordered();
    let text = match all.len().saturating_sub(heads.shown().len()) {
        0 => "Columns".to_owned(),
        1 => "1 column folded".to_owned(),
        folded => format!("{folded} columns folded"),
    };
    let button = Tip::new("Columns")
        .text("Opens the list of all columns, to show and hide them. Those without room at this width are folded.")
        .show(ui.button(text));
    Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let row_points = ui.spacing().interact_size.y;
        ScrollArea::vertical().show_rows(ui, row_points, all.len(), |ui, seen| {
            for &uid in all.get(seen).unwrap_or_default() {
                let was = heads.shown().contains(&uid);
                let mut is_shown = was;
                let check = ui.checkbox(&mut is_shown, heads.title(uid));
                let text = match (was, heads.is_hidden(uid)) {
                    (true, _) => "A click hides it.",
                    (false, true) => "Hidden. A click shows it.",
                    (false, false) => "Folded, as it has no room at this width. A click shows it, and another folds.",
                };
                Tip::new(heads.title(uid)).text(text).show(check);
                if is_shown && !was {
                    heads.show(uid);
                } else if was && !is_shown {
                    heads.hide(uid);
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_count_is_read_in_threes() {
        let words = [0, 1, 401, 1_000, 1_000_000].map(|rows| rows_words(RowCount::new(rows)));
        assert_eq!(words, ["0 rows", "1 row", "401 rows", "1 000 rows", "1 000 000 rows"]);
    }
}
