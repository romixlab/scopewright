//! One input of the list: its tick and name, its state, its level, and what is open under it.

use crate::drawn::Drawn;
use crate::model::{Ask, Key};
use crate::{meter, setup, trouble, verdict};
use egui::Ui;
use sw_api::sw_session_api::SourceInfoOwned;
use ve_theme::props::Checkbox;

/// Draws `source` with everything that belongs to it; what the person asked for.
// TODO(REC-1): the round button, the state in a word, rate and bits, length and size
pub(crate) fn row(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let key = Key::of(&source.source);
    tick(ui, drawn, source, &key);
    let ask = meter::meter(ui, drawn, source, meter::Size::Row);
    verdict::verdict(ui, drawn, source);
    let ask = ask.or(trouble::trouble(ui, drawn, source));
    if drawn.view.set_up.contains(&key) {
        ask.or(setup::set_up(ui, drawn, source))
    } else {
        ask
    }
}

/// The tick and the name.
fn tick(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned, key: &Key) {
    let mut on = drawn.view.ticked.contains(key);
    let why = if !source.live {
        Some("Its device is not connected")
    } else if source.blocked.is_some() {
        Some("It cannot be recorded")
    } else {
        None
    };
    let tooltip = "Tick to record it with the Record button above";
    let check = Checkbox::new(&mut on, source.name.as_str()).tooltip(tooltip).disabled_because(why);
    if ui.add(check).changed() {
        if on {
            drawn.view.ticked.insert(key.clone());
        } else {
            drawn.view.ticked.remove(key);
        }
    }
}
