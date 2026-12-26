//! The script of the tile among those of its project: the menu that shows another one or makes one, a new name for this
//! one, and its removal.

use crate::tile::{self, Choice};
use crate::view::{OLD, ScriptAsk, ScriptView};
use egui::{Key, TextEdit, Ui, WidgetInfo, WidgetType};
use sw_script_api::{SCRIPT_NAME_MAX, ScriptInfoOwned};
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tip};

/// The menu of scripts to a screen reader and to a test.
const MENU: &str = "Another script";

/// The field of the new name.
const NAME: &str = "Script name";

/// Why nothing is asked twice.
pub(crate) const WAITS: &str = "the last request has no answer yet";

/// The row of the script's name.
#[derive(Default)]
pub(crate) struct Manage {
    /// The name being written.
    name: Option<String>,
}

/// What the person asks in the row.
pub(crate) enum Managed {
    /// Show another script, or make one.
    Choose(Choice),
    /// Do this to the one shown.
    Ask(ScriptAsk),
}

impl Manage {
    /// Draws the row over `scripts`, those of the project. `is_waiting`: a request of the tile has no answer yet.
    pub(crate) fn ui(&mut self, ui: &mut Ui, view: &ScriptView, (scripts, is_waiting): (&[ScriptInfoOwned], bool)) -> Option<Managed> {
        let waiting = is_waiting.then_some(WAITS);
        ui.horizontal_wrapped(|ui| {
            if let Some(name) = &mut self.name {
                let done = rename(ui, name, waiting);
                if let Some(done) = done {
                    self.name = None;
                    return done.map(|name| Managed::Ask(ScriptAsk::Rename { name }));
                }
                return None;
            }
            let chosen = menu(ui, view, (scripts, is_waiting)).map(Managed::Choose);
            let help = "Gives the script another name. Its text and its runs stay.";
            if ui
                .add(ActionButton::new("Rename", help).disabled_because(waiting.or_else(|| why_old(view))))
                .clicked()
            {
                self.name = Some(view.info().name.to_string());
            }
            let why = waiting.or_else(|| why_no_remove(view));
            let help = "Takes the script out of the project. Undo brings it back.";
            let is_removed = ui.add(ActionButton::new("Remove", help).danger().disabled_because(why)).clicked();
            chosen.or_else(|| is_removed.then_some(Managed::Ask(ScriptAsk::Remove)))
        })
        .inner
    }
}

/// Why a script of an older version keeps its name and its place.
fn why_old(view: &ScriptView) -> Option<&'static str> {
    view.info().is_old.then_some(OLD)
}

fn why_no_remove(view: &ScriptView) -> Option<&'static str> {
    if view.info().is_old {
        Some(OLD)
    } else if view.running().is_some() {
        Some("it runs: stop it first")
    } else {
        view.is_edited()
            .then_some("its text is not saved: save it first, so that undo brings all of it back")
    }
}

/// The menu under the script's name: the others, and new ones.
fn menu(ui: &mut Ui, view: &ScriptView, (scripts, is_waiting): (&[ScriptInfoOwned], bool)) -> Option<Choice> {
    let name = sw_panels::shown(&view.info().name);
    let menu = ui.menu_button(format!("{name} {}", ph::CARET_DOWN), |ui| {
        let mut choice = tile::new_ones(ui, is_waiting);
        ui.separator();
        choice = tile::listed(ui, scripts, Some(view.script())).or(choice);
        if choice.is_some() {
            ui.close();
        }
        choice
    });
    menu.response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, MENU));
    Tip::new(name)
        .text("The script this tile shows. Click for another one of the project or a new one. A text not saved is kept.")
        .show(menu.response);
    menu.inner.flatten()
}

/// The field of the new `name`. Once the person is done: the name, or `None` when the old one stays.
fn rename(ui: &mut Ui, name: &mut String, waiting: Option<&'static str>) -> Option<Option<String>> {
    let field = ui.add(TextEdit::singleline(name).char_limit(SCRIPT_NAME_MAX).desired_width(ui.spacing().text_edit_width));
    field.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, NAME));
    let is_entered = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    Tip::new(NAME)
        .text("No other script of the project may have it. A / makes a folder: bench/sweep")
        .show(field);
    let why = waiting.or_else(|| {
        if name.trim().is_empty() {
            Some("a script's name is not blank")
        } else {
            (name.len() > SCRIPT_NAME_MAX).then_some("the name is too long")
        }
    });
    let is_kept = ui.add(ActionButton::new("Keep this name", "Renames the script").disabled_because(why)).clicked();
    if (is_kept || is_entered) && why.is_none() {
        return Some(Some(name.trim().to_owned()));
    }
    let is_cancelled = ui.add(ActionButton::new("Keep the old name", "Closes the field")).clicked();
    is_cancelled.then_some(None)
}
