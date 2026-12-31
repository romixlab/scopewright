//! The entries of modules in a menu that egui draws: of a table, of a device.

use crate::words::{about, label, title};
use egui::{Button, ScrollArea, TextWrapMode, Ui};
use sw_data_api::ModuleEntryPlaceOwned;
use sw_module_entries::Entry;
use ve_theme::Tip;

/// The share of the window's height that the entries of one module take at most; past it they scroll.
const HEIGHT_SHARE: f32 = 0.6;

/// An entry in a menu.
#[derive(Debug, Clone, Copy)]
pub struct Row<'e> {
    /// The entry.
    pub entry: &'e Entry,
    /// Its place in this menu.
    pub place: &'e ModuleEntryPlaceOwned,
    /// Why it is off for what was clicked, where the place itself is on.
    pub off: Option<&'e str>,
}

impl<'e> Row<'e> {
    /// `entry` in the menu of a device that speaks the API of the crate `api`, where it fits.
    #[must_use]
    pub fn on_device(entry: &'e Entry, api: &str) -> Option<Self> {
        Some(Self { entry, place: entry.on_device(api)?, off: None })
    }

    fn off(&self) -> Option<&'e str> {
        self.place.off.as_ref().map(|off| off.as_str()).or(self.off)
    }
}

/// Draws `rows`, those of each module in a submenu of its name, with a line between two groups; the entry that was clicked.
pub fn rows_ui<'e>(ui: &mut Ui, rows: &[Row<'e>]) -> Option<&'e Entry> {
    let mut chosen = None;
    let modules = rows.chunk_by(|a, b| a.entry.told.entry.module == b.entry.told.entry.module);
    for own in modules {
        let Some(first) = own.first() else { continue };
        let name = title(first.entry);
        let id = first.entry.told.entry.module.as_str();
        let shown = ui
            .push_id(("module-entries", id), |ui| ui.menu_button(name.as_str(), |ui| module_ui(ui, own)))
            .inner;
        Tip::new(name).text("What this module offers here").show(shown.response);
        chosen = shown.inner.flatten().or(chosen);
    }
    chosen
}

/// The entries of one module; the one that was clicked, which closes the menu.
fn module_ui<'e>(ui: &mut Ui, own: &[Row<'e>]) -> Option<&'e Entry> {
    let mut chosen = None;
    let height_points = ui.ctx().content_rect().height() * HEIGHT_SHARE;
    ScrollArea::vertical().max_height(height_points).show(ui, |ui| {
        ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
        let mut group = None;
        for row in own {
            if group.replace(row.entry.told.group).is_some_and(|last| last != row.entry.told.group) {
                ui.separator();
            }
            let (name, off) = (label(row.entry), row.off());
            // spirit-level: allow(ui-disabled-without-reason) the tip shown on it says why, by off_because
            let line = ui.push_id(row.entry.told.entry.id.as_str(), |ui| ui.add_enabled(off.is_none(), Button::new(name.as_str())));
            if Tip::new(name).text(about(row.entry)).off_because(off).show(line.inner).clicked() {
                chosen = Some(row.entry);
                ui.close();
            }
        }
    });
    chosen
}

#[cfg(test)]
mod tests {
    use super::{Row, rows_ui};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use sw_export::Modules;
    use sw_module_entries::made::{TITLE, a_step, entry, on_table, with, work};
    use sw_module_entries::{Entry, entries};

    /// The menu of a table without columns over two entries, one of them off; the id of the entry clicked.
    fn menu() -> Harness<'static, Option<String>> {
        let offered = vec![
            entry("smooth", vec![on_table(&[])], a_step()),
            entry("later", vec![on_table(&[])], work("other_api", "x")),
        ];
        let all: Vec<Entry> = entries(&with(offered), &Modules::built_in().expect("the app's own formats"));
        Harness::new_ui_state(
            move |ui, clicked: &mut Option<String>| {
                let row = |entry| Row {
                    entry,
                    place: Entry::on_table(entry, None).expect("it fits"),
                    off: None,
                };
                let rows: Vec<Row<'_>> = all.iter().map(row).collect();
                if let Some(entry) = rows_ui(ui, &rows) {
                    *clicked = Some(entry.told.entry.id.as_str().to_owned());
                }
            },
            None,
        )
    }

    #[test]
    fn the_entries_fold_under_the_name_and_the_id_of_their_module() {
        let mut h = menu();
        assert!(h.query_by_label("Do smooth").is_none(), "folded at first");
        h.get_by_label(TITLE).click();
        h.run_steps(4);
        assert!(h.get_by_label("Do later").accesskit_node().is_disabled());
        h.get_by_label("Do smooth").click();
        h.run_steps(4);
        assert_eq!(h.state().as_deref(), Some("smooth"));
        assert!(h.query_by_label("Do smooth").is_none(), "a choice closes the menu");
    }

    #[test]
    fn an_entry_that_is_off_says_why_and_is_not_chosen() {
        let mut h = menu();
        h.get_by_label(TITLE).click();
        h.run_steps(4);
        h.get_by_label("Do later").hover();
        h.run_steps(60);
        assert!(h.query_by_label_contains("the app runs no work of the contract other_api yet").is_some());
        h.get_by_label("Do later").click();
        h.run_steps(4);
        assert_eq!(h.state(), &None);
    }
}
