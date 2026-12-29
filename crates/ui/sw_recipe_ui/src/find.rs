//! A long list in a menu: as high as the window has room for, with a field that finds a table in it.

use egui::{ScrollArea, TextEdit, Ui};
use ve_theme::{Tip, UiExt as _};

/// The lines a menu keeps free for its frame and for a hint under the list.
const SPARE_LINES: f32 = 3.0;
/// The least height a list has before it scrolls where the window has room for it, in points.
const LEAST: f32 = 240.0;

/// What a list lies in, which says how much of the window it may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListIn {
    /// The menu of a button: it opens below or above it.
    Menu,
    /// A menu beside another one, which moves up as far as it must.
    SubMenu,
}

impl ListIn {
    /// The share of the window's height that the menu may take.
    const fn share(self) -> f32 {
        match self {
            Self::Menu => 0.5,
            Self::SubMenu => 1.0,
        }
    }
}

/// The scroll area of a long list in a menu, under what the menu `ui` has so far. A list that came after the menu opened
/// gets its height too: the menu is then only as high as what it had.
pub fn list_area(ui: &Ui, within: ListIn) -> ScrollArea {
    let window = ui.ctx().content_rect().height();
    let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let beside = ui.min_rect().height() + SPARE_LINES * row;
    let height = (window * within.share() - beside).max(LEAST).min(window - beside).max(row);
    ScrollArea::vertical().max_height(height).min_scrolled_height(height)
}

/// What is typed to find a table in a menu.
#[derive(Debug, Clone, Default)]
pub struct TableFind(String);

impl TableFind {
    /// A field to find a table, and those of `tables` whose `path` holds what is typed; `line` draws one, a line high.
    pub fn ui<T>(&mut self, ui: &mut Ui, within: ListIn, tables: &[T], path: impl Fn(&T) -> &str, mut line: impl FnMut(&mut Ui, &T)) {
        let label = ui.label("Find a table");
        // what the menu has so far: a menu that is measured has more room than it takes
        let width = ui.min_rect().width();
        let field = ui.add(TextEdit::singleline(&mut self.0).desired_width(width)).labelled_by(label.id);
        Tip::new("Find a table").text("Lists the tables with this in their path.").show(field);
        let find = self.0.trim().to_lowercase();
        let found: Vec<&T> = tables.iter().filter(|table| path(table).to_lowercase().contains(&find)).collect();
        if found.is_empty() {
            ui.muted_label("No table of the project is called so.");
        }
        let row = ui.spacing().interact_size.y;
        list_area(ui, within).show_rows(ui, row, found.len(), |ui, rows| {
            for table in found.get(rows).unwrap_or_default() {
                // by its path: a line that another table takes is another line
                ui.push_id(path(table), |ui| line(ui, table));
            }
        });
    }
}
