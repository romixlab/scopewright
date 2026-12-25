//! What the script's runs left on. It stays listed until it is off, also over the next runs, or until the person says
//! that it may stay on.

use crate::view::{Back, ScriptAsk, ScriptView};
use egui::{RichText, Ui, WidgetInfo, WidgetType};
use sw_script_api::{LeftOnOwned, ScriptRunOn, ScriptRunOwned};
use ve_theme::{ActionButton, Tip, UiExt as _};

/// Of the ended `runs` of a script on this session's devices, the newest first: what they left on, each path once.
pub(crate) fn of(runs: &[ScriptRunOwned]) -> Vec<LeftOnOwned> {
    let mut all: Vec<LeftOnOwned> = Vec::new();
    for run in runs.iter().filter(|run| run.ended.is_some() && matches!(run.on, ScriptRunOn::Session)) {
        for left in run.left_on.iter() {
            if !all.iter().any(|known| known.path == left.path) {
                all.push(left.clone());
            }
        }
    }
    all
}

/// Draws what is left on, each with the buttons that end that. Returns what the person asks.
pub(crate) fn ui(ui: &mut Ui, view: &ScriptView) -> Option<ScriptAsk> {
    let mut ask = None;
    if !view.left().is_empty() {
        ui.label(RichText::new("Still on after the script").strong());
        for left in view.left() {
            ui.horizontal(|ui| ask = row(ui, left).or(ask.take()));
        }
    }
    let demo = view.run().filter(|run| run.ended.is_some() && !run.left_on.is_empty());
    if let Some(run) = demo.filter(|run| !matches!(run.on, ScriptRunOn::Session)) {
        // a path here names a device of the demo; the person's own may have the same one
        ui.label(RichText::new("Still on at the end of the try").strong());
        ui.muted_label("It ran on the demo dongle, which is gone: nothing is left to switch off.");
        run.left_on.iter().for_each(|left| path(ui, left));
    }
    ask
}

/// One thing left on: what it is, the button that takes it back and the one that lets it be.
fn row(ui: &mut Ui, left: &LeftOnOwned) -> Option<ScriptAsk> {
    let back = Back::of(left);
    let (name, help) = match &back {
        Some(Back::Write { before, .. }) => ("Put back", format!("Writes its value from before the run: {}", sw_panels::shown(before))),
        Some(Back::Call { path }) => ("Switch off", format!("Calls `{path}`")),
        None => ("Switch off", "Switches it off".to_owned()),
    };
    let why = back
        .is_none()
        .then_some("no command beside it switches it off, and its value from before the run is not known");
    let is_back = named(ui, ActionButton::new(name, help).disabled_because(why), (name, left, why.is_none()));
    let help = "Takes it off this list: it is on because you want it so. The device is not touched.";
    let is_left = named(ui, ActionButton::new("Leave on", help), ("Leave on", left, true));
    path(ui, left);
    let back = back.filter(|_| is_back).map(ScriptAsk::TakeBack);
    back.or_else(|| is_left.then(|| ScriptAsk::LeaveOn { path: left.path.to_string() }))
}

/// Draws `button`, which a screen reader calls by its `name` and what it is about. Whether it was clicked.
fn named(ui: &mut Ui, button: ActionButton, (name, left, is_enabled): (&str, &LeftOnOwned, bool)) -> bool {
    let button = ui.add(button);
    button.widget_info(|| WidgetInfo::labeled(WidgetType::Button, is_enabled, format!("{name} {}", left.path.as_str())));
    button.clicked()
}

/// The path of what was left on.
fn path(ui: &mut Ui, left: &LeftOnOwned) {
    let path = left.path.as_str();
    let label = ui.label(RichText::new(path).monospace());
    Tip::new(path)
        .text("The script switched it on or wrote it, and did not take it back before it ended")
        .show(label);
}
