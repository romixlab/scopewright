//! What the panel says of an input whose device does not offer the rate and bits it was asked for any more, and the
//! choice that settles it (REC-22).

use crate::model::Ask;
use crate::parts::Input;
use crate::row::format_text;
use egui::Ui;
use sw_api::sw_session_api::InputInfoOwned;
use ve_theme::{ActionButton, UiExt as _};

/// The line of an input that is used at other rates and bits than it was asked for: which, and which instead. `None`
/// while it is used as asked.
pub(crate) fn words(info: &InputInfoOwned) -> Option<String> {
    let asked = info.missed.as_ref().and_then(format_text)?;
    let used = info.format.as_ref().and_then(format_text);
    let instead = used.map_or_else(String::new, |used| format!(" It records at {used} instead."));
    Some(format!(
        "Asked for {asked}, which the device does not offer any more.{instead} Set up offers the choice."
    ))
}

/// Draws the choice to stay at what `input` is used at, beside its other rates and bits; the format a click asks for.
/// Nothing for one that is used as asked.
pub(crate) fn choice(ui: &mut Ui, input: Input<'_>) -> Option<Ask> {
    let info = input.info?;
    let asked = info.missed.as_ref().and_then(format_text)?;
    ui.muted_label(format!("{asked} was asked for and is not offered. Choose another, or keep the one in use."));
    let used = info.format?;
    let text = format_text(&used)?;
    let tip = format!("Makes {text} your choice for this device in place of {asked}. The warning goes");
    let button = ActionButton::new(format!("Keep {text}"), tip).disabled_because(input.off);
    ui.add(button).clicked().then(|| Ask::SetFormat(input.source.source.clone(), used))
}
