//! What a menu says of an entry of a module.

use sw_data_api::ModuleEffect;
use sw_module_entries::{Entry, Runs};

/// The name of the module of `entry` with its id: `Bench (org.example.bench)`.
#[must_use]
pub fn title(entry: &Entry) -> String {
    let (label, id) = (entry.told.module.says_label.as_str(), entry.told.entry.module.as_str());
    if label.is_empty() {
        id.to_owned()
    } else {
        format!("{} ({id})", sw_panels::shown_name(label))
    }
}

/// What `entry` is called; its id where its module gives it no name.
#[must_use]
pub fn label(entry: &Entry) -> String {
    let label = entry.told.says_label.as_str();
    sw_panels::shown_name(if label.is_empty() { entry.told.entry.id.as_str() } else { label })
}

/// What `entry` does, in the words of its module and then in those of the app.
pub(crate) fn about(entry: &Entry) -> String {
    let does = match entry.runs() {
        Some(Runs::Step(_)) => " Opens the view of its step on this table.",
        Some(Runs::Export(_)) => " Opens the export window with its format chosen.",
        Some(Runs::Reader(_)) => " Asks for a file and opens its import window.",
        Some(Runs::Call(_)) => called(entry.told.effect),
        Some(Runs::Pipeline(_)) | None => "",
    };
    let network = if entry.told.module.has_network {
        " The module has the network and may send on what it gets."
    } else {
        ""
    };
    format!("The module {} says: {}{does}{network}", title(entry), entry.told.says_help.as_str())
}

/// What a call does by the word of its module, `effect`, and whether it asks first.
const fn called(effect: Option<ModuleEffect>) -> &'static str {
    match effect {
        Some(ModuleEffect::Read) => " Calls the module at once. It says that this changes nothing.",
        Some(ModuleEffect::Edit) => " Calls the module at once. It says that what this changes can be changed back.",
        Some(ModuleEffect::Outbound) => " Calls the module, which sends something out of this PC. You are asked each time.",
        Some(ModuleEffect::Destructive | ModuleEffect::Unknown(_)) | None => {
            " Calls the module, and something may be lost. You are asked each time."
        }
    }
}
