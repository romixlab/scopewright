//! What the window of many files shows: its files, the settings of a reader, and the file picked (DATA-15).

use super::super::super::frame::Button;
use super::super::words::{counted, many};
use super::super::{Stop, detail, notes, parts_ui, progress};
use super::entry::{Entry, Import, Look};
use super::{HowFar, ManyImportWindow, groups, list_ui};
use egui::Ui;
use ve_theme::props::{hint, notice};
use ve_theme::{ActionButton, Answers, Tokens, Tone};
use ww_si::Count;
use ww_si::units::Item;

impl ManyImportWindow {
    pub(super) fn choices(&mut self, ui: &mut Ui) {
        if self.import.is_some() {
            self.import_ui(ui);
            return;
        }
        let space = Tokens::of_ui(ui).space;
        self.outcome_ui(ui);
        self.files_ui(ui);
        list_ui::left_out_ui(ui, &self.left);
        ui.add_space(space.m);
        self.look_ui(ui);
        self.group_ui(ui);
        ui.add_space(space.m);
        let count = self.target.condition_count();
        if let Some(file) = self.files.get_mut(self.picked) {
            let is_changed = ui.push_id(("sw_import_ui.of_file", self.picked), |ui| preview_ui(ui, file, count)).inner;
            self.is_changed |= is_changed;
        }
        ui.add_space(space.m);
        hint(ui, "For every table of every file:");
        self.target.replace_ui(ui);
        ui.add_space(space.s);
        self.target.about_ui(ui, true);
    }

    /// What the last import left, where one ran.
    fn outcome_ui(&self, ui: &mut Ui) {
        let count = |is: fn(&Import) -> bool| self.files.iter().filter(|file| is(&file.import)).count();
        let done = count(|import| *import == Import::Done);
        let failed = count(|import| matches!(import, Import::Failed(_)));
        let missed = count(|import| *import == Import::NotReached);
        if done > 0 {
            notice(
                ui,
                Tone::Good,
                format!("{} taken into the project, marked in the list.", counted(many(done), "file")),
            );
        }
        if failed + missed > 0 {
            let left = format!(
                "Not in the project: {} failed, {missed} not reached. The list says why.",
                counted(many(failed), "file")
            );
            notice(ui, Tone::Warn, left);
        }
    }

    /// The reader and the settings of the group that the file shown belongs to.
    fn group_ui(&mut self, ui: &mut Ui) {
        if let Some(group) = groups::choice_ui(ui, &self.groups, self.files.get(self.picked).and_then(|file| file.group)) {
            self.picked = self.files.iter().position(|file| file.group == Some(group)).unwrap_or(self.picked);
        }
        let Some(of) = self.files.get(self.picked).and_then(|file| file.group) else {
            return;
        };
        let is_changed = self
            .groups
            .get_mut(of)
            .is_some_and(|group| ui.push_id(("sw_import_ui.group", of), |ui| group.ui(ui)).inner);
        if is_changed {
            self.is_changed = true;
            self.look_again(Some(of));
        }
    }

    /// The look that runs, or that some files wait for one.
    fn look_ui(&mut self, ui: &mut Ui) {
        if self.is_looking() {
            let how_far = self.run.map(|run| run.how_far).unwrap_or_default();
            hint(ui, format!("Looking at the files{}", self.now(how_far)));
            progress(ui, how_far.done, "the look at the files");
            let is_stopping = self.run.is_some_and(|run| run.is_unwanted);
            let stop = ActionButton::new("Stop looking", "Ends it. The choices stay, and so does what was found");
            if ui.add(stop.disabled_because(is_stopping.then_some("It is being stopped"))).clicked() {
                self.stop_look();
            }
            return;
        }
        if self
            .files
            .iter()
            .any(|file| file.group.is_some() && matches!(file.look, Look::Old | Look::Failed(_)))
        {
            let again = ActionButton::new("Look again", "Looks at the files that were not looked at, or could not be read");
            if ui.add(again).clicked() {
                self.look_again(None);
            }
        }
    }

    /// Which file work is at, to end a sentence: `: b.txt`; empty where that is not known.
    fn now(&self, how_far: HowFar) -> String {
        let at = how_far.now.and_then(|at| usize::try_from(at.get()).ok());
        let file = at.and_then(|at| self.files.get(at));
        file.map(|file| format!(": {}", file.shown_name())).unwrap_or_default()
    }

    /// The import that runs, in place of the choices: they are of no use until it has ended.
    fn import_ui(&mut self, ui: &mut Ui) {
        let asked = self.files.iter().filter(|file| file.import == Import::Asked).count();
        let Some((how_far, stop)) = self.import else { return };
        hint(ui, "They are being taken in. The window can be closed: the import goes on.");
        hint(ui, format!("Reading {}{}", counted(many(asked), "file"), self.now(how_far)));
        progress(ui, how_far.done, "the import");
        let off = (stop != Stop::No).then_some("It is being stopped");
        let about = "Ends it. The files read by then are taken in, and the list says which";
        if ui.add(ActionButton::new("Stop the import", about).disabled_because(off)).clicked()
            && let Some((_, stop)) = &mut self.import
        {
            *stop = Stop::Due;
        }
    }

    /// What was refused, and the buttons.
    pub(super) fn answers(&self, ui: &mut Ui, answers: &mut Answers<Button>) {
        if let Some(why) = &self.refused {
            notice(ui, Tone::Crit, format!("The import ended: {why}."));
        }
        let common = self.common();
        let off = self.off(&common);
        if let Some(why) = &off {
            hint(ui, format!("{why}."));
        }
        let ready = self.ready(&common);
        let all = self.files.iter().filter(|file| file.import != Import::Done).count();
        let add = if ready.len() == all {
            format!("Add {}", counted(many(all), "file"))
        } else {
            format!("Add {} of {}", ready.len(), counted(many(all), "file"))
        };
        let close = if self.import.is_some() {
            ActionButton::new("Close", "Closes the window. The import goes on")
        } else {
            ActionButton::new("Cancel", "Closes the window. Nothing more is taken in")
        };
        answers.button(close.key("Esc"), Button::Close);
        let about = "Reads each file whole and adds its tables to the project";
        answers.button(ActionButton::new(add, about).primary().key("Enter").disabled_because(off), Button::TakeIn);
    }
}

/// Draws what `file` holds, where the person added `count` conditions. Whether what is taken in changed.
fn preview_ui(ui: &mut Ui, file: &mut Entry, count: Count<Item, u64>) -> bool {
    ui.strong(format!("In the file {}", file.shown_name()));
    hint(ui, format!("It has {}.", ve_basics::trim::bytes_text(file.size.get())));
    if let Look::Failed(why) = &file.look {
        notice(ui, Tone::Crit, format!("The file can't be read: {why}."));
        return false;
    }
    if let Some(why) = &file.off {
        notice(ui, Tone::Crit, format!("{why}."));
        return false;
    }
    let is_old = file.look != Look::Good;
    let Some(holds) = &mut file.holds else {
        hint(ui, "It was not looked at yet.");
        return false;
    };
    if is_old {
        hint(ui, "What is shown is from before the last change.");
    }
    let found = &holds.looked.found;
    let parts = found.parts.len();
    let is_of_the_file = |place| detail::table_of(place).is_none_or(|table| table >= parts);
    notes::show(ui, "file", &found.notes, is_of_the_file, |_| None);
    let change = parts_ui::show(ui, holds);
    parts_ui::warnings_ui(ui, holds, count);
    let is_changed = change.is_some_and(|change| holds.change(change));
    let space = Tokens::of_ui(ui).space;
    ui.add_space(space.m);
    detail::show(ui, holds);
    ui.add_space(space.m);
    notes::left_out_ui(ui, &holds.looked.found.left_out);
    is_changed
}
