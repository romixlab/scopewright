//! The list of the files: which are taken, how each stands, and what was left out before (DATA-15).

use super::super::super::controls::{cell, name, row_height};
use super::super::words::{counted, length};
use super::entry::Common;
use super::{ManyImportWindow, ManyLeftOut};
use egui::{Button, Checkbox, Label, ScrollArea, Ui, WidgetInfo, WidgetType};
use ve_basics::fold_rest;
use ve_theme::props::hint;
use ve_theme::{ActionButton, Tip, Tokens, UiExt as _};

/// How many files are in view at once.
const FILES_IN_VIEW: usize = 8;
/// How many names of what was left out are in view at once.
const NAMES_IN_VIEW: usize = 6;
/// Widths of the cells of a file, in points.
const TAKE_WIDTH: f32 = 24.0;
const NAME_WIDTH: f32 = 250.0;
const MARK_WIDTH: f32 = 110.0;
const WHY_WIDTH: f32 = 330.0;

impl ManyImportWindow {
    /// Draws the files, and takes what the person ticks and picks.
    pub(super) fn files_ui(&mut self, ui: &mut Ui) {
        self.head_ui(ui);
        let common = self.common();
        let height = row_height(ui);
        let gap = Tokens::of_ui(ui).space.xs;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = gap;
            let area = ScrollArea::vertical()
                .id_salt("sw_import_ui.files")
                .max_height((height + gap) * FILES_IN_VIEW as f32);
            area.show_rows(ui, height, self.files.len(), |ui, seen| {
                for at in seen {
                    ui.horizontal(|ui| self.row_ui(ui, at, &common));
                }
            });
        });
    }

    /// How many files are taken, and the buttons that take all or none.
    fn head_ui(&mut self, ui: &mut Ui) {
        let can = self.files.iter().filter(|file| file.no_tick().is_none()).count();
        let wanted = self.files.iter().filter(|file| file.is_wanted()).count();
        ui.horizontal_wrapped(|ui| {
            let heading = ui.strong(counted(length(&self.files), "file"));
            Tip::new("Files").text("Click a name to see what is in it").show(heading);
            ui.muted_label(format!("{wanted} picked"));
            let none = (can == 0).then_some("There is no file to pick");
            let all = ActionButton::new("Pick all files", "Takes every file that can be read")
                .disabled_because(none.or((wanted == can).then_some("Every file is picked")));
            let all_off = ActionButton::new("Pick no file", "Takes no file, to pick a few")
                .disabled_because(none.or((wanted == 0).then_some("No file is picked")));
            let is_ticked = match (ui.add(all).clicked(), ui.add(all_off).clicked()) {
                (true, _) => true,
                (_, true) => false,
                _ => return,
            };
            self.is_changed = true;
            self.files.iter_mut().for_each(|file| file.is_ticked = is_ticked);
        });
    }

    /// One file: whether it is taken, its name, how it stands, and why.
    fn row_ui(&mut self, ui: &mut Ui, at: usize, common: &Common) {
        let fault = self.fault(at, common);
        let is_shown = self.picked == at;
        let Some(file) = self.files.get_mut(at) else { return };
        let (shown, mark) = (file.shown_name(), file.mark(fault.as_ref()));
        let is_ticked = cell(ui, TAKE_WIDTH, |ui| {
            let mut is_ticked = file.is_wanted();
            let off = file.no_tick().map(str::to_owned);
            let check = ui.add_enabled(off.is_none(), Checkbox::new(&mut is_ticked, ""));
            let label = format!("Take the file {shown}");
            check.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, check.enabled(), is_ticked, &label));
            let is_changed = check.changed();
            Tip::new(label).text("On, its tables are taken into the project").off_because(off).show(check);
            is_changed.then_some(is_ticked)
        });
        if let Some(is_ticked) = is_ticked {
            file.is_ticked = is_ticked;
            self.is_changed = true;
        }
        cell(ui, NAME_WIDTH, |ui| {
            let button = ui.add(Button::selectable(is_shown, shown.as_str()).truncate());
            let label = format!("Show the file {shown}");
            button.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, is_shown, &label));
            if button.clicked() {
                self.picked = at;
            }
            Tip::new(shown).text("A click shows its tables, and the settings of its reader").show(button);
        });
        cell(ui, MARK_WIDTH, |ui| {
            let about = if mark.why.is_empty() {
                "Nothing is wrong with it"
            } else {
                mark.why.as_str()
            };
            ui.badge(mark.word, mark.tone, about);
        });
        if !mark.why.is_empty() {
            cell(ui, WHY_WIDTH, |ui| {
                let label = ui.add(Label::new(mark.why.as_str()).truncate());
                Tip::new(mark.word).text(mark.why.as_str()).show(label);
            });
        }
    }
}

/// Draws what the person gave and is not in the list, each kind under a fold.
pub(super) fn left_out_ui(ui: &mut Ui, left: &ManyLeftOut) {
    let unknown = counted(length(&left.unknown), "file");
    let over = counted(length(&left.over), "file");
    let kinds = [
        (
            &left.unknown,
            format!("{unknown} of the folder left out: no reader knows them"),
            "A file whose name ends in another way can still be picked by itself",
        ),
        (
            &left.others,
            format!(
                "{} in the folder left out: only the files right in it are taken",
                counted(length(&left.others), "folder")
            ),
            "Drop such a folder by itself to take its files",
        ),
        (
            &left.over,
            format!("{over} left out: there are more than one import takes"),
            "Take them in with another import",
        ),
        (
            &left.cut,
            "Not all of the folder was looked at: it has too much in it".to_owned(),
            "Files past the most that is looked at are not in the list. Pick them by themselves",
        ),
    ];
    for (at, (names, header, about)) in kinds.into_iter().enumerate().filter(|(_, (names, ..))| !names.is_empty()) {
        let (header, _) = fold_rest(ui, ("sw_import_ui.many_left", at), header, |ui| {
            hint(ui, format!("{about}."));
            let height = ui.text_style_height(&egui::TextStyle::Body);
            let area = ScrollArea::vertical()
                .id_salt(("sw_import_ui.many_left_names", at))
                .max_height(height * NAMES_IN_VIEW as f32);
            area.show_rows(ui, height, names.len(), |ui, seen| {
                for one in names.iter().take(seen.end).skip(seen.start) {
                    let label = ui.add(Label::new(sw_panels::shown_name(one)).truncate());
                    name(&label, WidgetType::Label, &sw_panels::shown_name(one));
                }
            });
        });
        Tip::new("Left out").text(about).show(header);
    }
}
