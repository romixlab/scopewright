//! The roles with no device now, and what each waits for.

use crate::model::{Command, Shown};
use crate::{Asks, role_key};
use egui::{Button, Ui};
use std::collections::BTreeSet;
use sw_api::sw_api_types::RoleBindingOwned;
use ve_theme::{Tone, UiExt as _};

/// Why Remove is off while the last command for this role is still on its way.
const WORKING: &str = "The last command for this role is still on its way";

/// "Roles without a device": each with the product it takes; nothing while every role has its device.
pub(crate) fn waiting(ui: &mut Ui, shown: &Shown, busy: &BTreeSet<String>, confirm_remove: &mut Option<String>, asks: &mut Asks) {
    let mut waiting = shown.roles.iter().filter(|role| role.device.is_none()).peekable();
    if waiting.peek().is_none() {
        return;
    }
    ui.section_header("Roles without a device", "Roles of this session whose device is not here");
    for role in waiting {
        let name = role.role.0.as_str();
        ui.horizontal_wrapped(|ui| {
            ui.strong(name).on_hover_text("The role: what commands, agents and tracks name a device by");
            let product = role.product.as_str();
            if role.pinned {
                ui.badge("kept", Tone::Neutral, "The role is kept for one serial number; no other device takes it");
                ui.muted_label(format!("waits for its own {product}"));
            } else {
                ui.muted_label(format!("takes the next {product} without a role"));
            }
            if confirm_remove.as_deref() == Some(name) {
                confirm_remove_buttons(ui, role, asks, confirm_remove);
            } else {
                let working = busy.contains(&role_key(name));
                let remove = ui
                    .add_enabled(!working, Button::new("Remove…"))
                    .on_hover_text("Takes this role out of the session; its device, if it comes back, gets a new one")
                    .on_disabled_hover_text(WORKING);
                if remove.clicked() {
                    *confirm_remove = Some(name.to_owned());
                }
            }
        });
    }
}

/// "Cancel" and "Confirm remove" in place of the armed role's Remove button.
fn confirm_remove_buttons(ui: &mut Ui, role: &RoleBindingOwned, asks: &mut Asks, confirm_remove: &mut Option<String>) {
    let name = role.role.0.as_str();
    ui.muted_label(format!("Remove {name}?"));
    if ui.button("Cancel").clicked() {
        *confirm_remove = None;
    }
    if ui.button("Confirm remove").on_hover_text("Takes this role out of the session").clicked() {
        asks.send_role(name, Command::Remove(role.role.clone()), format!("Removing {name}"));
        *confirm_remove = None;
    }
}
