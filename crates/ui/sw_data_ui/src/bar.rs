//! The bar over the list and the tiles: New, Import, Paste, Keep a file, From selection.

use crate::acts::Act;
use egui::{Ui, WidgetInfo, WidgetType};
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tip};

/// The menu's name.
const NEW: &str = "New";

/// Draws the bar on one line, wrapped where the tile is narrow; what was clicked.
pub(crate) fn ui(ui: &mut Ui) -> Option<Act> {
    ui.horizontal_wrapped(|ui| {
        let mut clicked = new(ui);
        for act in Act::BAR {
            if ui.add(act.button(act.label())).clicked() {
                clicked = Some(act);
            }
        }
        clicked
    })
    .inner
}

/// The menu of what can be made from nothing.
fn new(ui: &mut Ui) -> Option<Act> {
    let menu = ui.menu_button(format!("{} {NEW} {}", ph::PLUS, ph::CARET_DOWN), |ui| {
        let picked = Act::NEW.into_iter().find(|&act| ui.add(act.button(act.label())).clicked());
        if picked.is_some() {
            ui.close();
        }
        picked
    });
    menu.response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, NEW));
    Tip::new(NEW).text("Makes a table, a note, a script or a folder").show(menu.response);
    menu.inner.flatten()
}

/// The small "+" that brings something into a group, named `name`.
pub(crate) fn plus(act: Act, name: String) -> ActionButton {
    ActionButton::icon(ph::PLUS, name, act.help()).disabled_because(act.off())
}
