//! The question before an export writes over a file, or writes several.

use crate::window::Button;
use egui::Ui;
use sw_api::sw_session_api::ExportTargetOwned;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Answers, Tone};

/// Asks whether to write `files`, each named, with those that are there already.
pub(crate) fn ask(ui: &mut Ui, answers: &mut Answers<Button>, files: &[ExportTargetOwned]) {
    let there = files.iter().filter(|file| file.exists).count();
    let name = |file: &ExportTargetOwned| {
        let path = file.path.0.as_str();
        match (files.len(), file.exists) {
            (0 | 1, true) => format!("{path} is there already."),
            (_, true) => format!("{path} (there already)"),
            (_, false) => path.to_owned(),
        }
    };
    let names: Vec<String> = files.iter().map(name).collect();
    let names = names.join("\n");
    let shown = if files.len() > 1 {
        format!("This export writes {} files:\n{names}", files.len())
    } else {
        names
    };
    notice(ui, Tone::Warn, shown);
    answers.button(ActionButton::new("Another name", "Writes nothing, and changes no file"), Button::OtherFile);
    let write = match (files.len(), there) {
        (0 | 1, 0) => ActionButton::new("Write file", "Writes this file").primary(),
        (several, 0) => ActionButton::new(format!("Write {several} files"), "Writes all of them, over none").primary(),
        (0 | 1, _) => ActionButton::new("Replace file", "Writes over that file").danger(),
        (several, _) => {
            ActionButton::new(format!("Write {several}, replace {there}"), "Writes all of them, over those there already").danger()
        }
    };
    answers.button(write, Button::Replace);
}
