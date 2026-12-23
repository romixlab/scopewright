//! The roles with no device now, and what each waits for.

use crate::model::{Command, Shown};
use crate::{Asks, role_key};
use egui::Ui;
use std::collections::BTreeSet;
use ve_theme::{ConfirmButton, Tip, Tone, UiExt as _};

/// Why Remove is off while the last command for this role is still on its way.
const WORKING: &str = "The last command for this role is still on its way";

/// "Roles without a device": each with the product it takes; nothing while every role has its device.
pub(crate) fn waiting(ui: &mut Ui, shown: &Shown, busy: &BTreeSet<String>, asks: &mut Asks) {
    let mut waiting = shown.roles.iter().filter(|role| role.device.is_none()).peekable();
    if waiting.peek().is_none() {
        return;
    }
    ui.section_header("Roles without a device", "Roles of this session whose device is not here");
    for role in waiting {
        let name = role.role.0.as_str();
        ui.horizontal_wrapped(|ui| {
            Tip::new("Role").text("What commands, agents and tracks name a device by").show(ui.strong(name));
            let product = role.product.as_str();
            if role.pinned {
                ui.badge("kept", Tone::Neutral, "The role is kept for one serial number; no other device takes it");
                ui.muted_label(format!("waits for its own {product}"));
            } else {
                ui.muted_label(format!("takes the next {product} without a role"));
            }
            let working = busy.contains(&role_key(name));
            let help = "Takes this role out of the session; its device, if it comes back, gets a new one";
            let remove = ConfirmButton::new(("remove", name), "Remove…", help)
                .question(format!("Remove {name}?"))
                .confirm("Confirm remove", "Takes this role out of the session")
                .disabled_because(working.then_some(WORKING))
                .show(ui);
            if remove.confirmed {
                asks.send_role(name, Command::Remove(role.role.clone()), format!("Removing {name}"));
            }
        });
    }
}
