//! The roles with no device now, and what each waits for.

use crate::model::Shown;
use egui::Ui;
use ve_theme::{Tone, UiExt as _};

/// "Roles without a device": each with the product it takes; nothing while every role has its device.
pub(crate) fn waiting(ui: &mut Ui, shown: &Shown) {
    let mut waiting = shown.roles.iter().filter(|role| role.device.is_none()).peekable();
    if waiting.peek().is_none() {
        return;
    }
    ui.section_header("Roles without a device", "Roles of this session whose device is not here");
    for role in waiting {
        ui.horizontal_wrapped(|ui| {
            ui.strong(role.role.0.as_str())
                .on_hover_text("The role: what commands, agents and tracks name a device by");
            let product = role.product.as_str();
            if role.pinned {
                ui.badge("kept", Tone::Neutral, "The role is kept for one serial number; no other device takes it");
                ui.muted_label(format!("waits for its own {product}"));
            } else {
                ui.muted_label(format!("takes the next {product} without a role"));
            }
        });
    }
}
