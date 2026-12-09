//! The grants in force, each with its Revoke.

use crate::model::{Command, Shown};
use crate::{Ask, actors, approvals, text};
use egui::Ui;
use sw_api::sw_api_types::{GrantOwned, SessionTime};
use ve_theme::UiExt as _;

/// "Grants": who may do what without asking, on which device, until when.
pub(crate) fn list(ui: &mut Ui, shown: &Shown, now: SessionTime, asks: &mut Vec<Ask>) {
    ui.section_header(
        format!("Grants ({})", shown.grants.len()),
        "Calls an actor may make without asking, beyond the policy. Grant for this session on a waiting call makes one",
    );
    if shown.grants.is_empty() {
        ui.muted_label("No grants. Grant for this session on a waiting call makes one.");
        return;
    }
    for grant in &shown.grants {
        ui.push_id(grant.id.0, |ui| ui.horizontal_wrapped(|ui| row(ui, shown, grant, now, asks)));
    }
}

fn row(ui: &mut Ui, shown: &Shown, grant: &GrantOwned, now: SessionTime, asks: &mut Vec<Ask>) {
    actors::name(ui, &shown.actors, grant.spec.actor);
    ui.label(text::device(&grant.spec.device)).on_hover_text("The devices the grant covers");
    approvals::effects(ui, grant.spec.effects);
    let by = text::actor_name(&shown.actors, grant.by);
    ui.muted_label(format!("{}, by {by}", text::grant_end(grant.spec.ends, now)))
        .on_hover_text("How long the grant lasts, and who gave it");
    // spirit-level: allow(ui-destructive-unconfirmed) revoking only narrows what an agent may do; its next such call asks again
    let revoke = ui
        .button("Revoke")
        .on_hover_text("Ends the grant: the actor's next such call follows the policy again");
    if revoke.clicked() {
        let who = text::actor_name(&shown.actors, grant.spec.actor);
        asks.push(Ask {
            command: Command::Revoke(grant.id),
            what: format!("Revoke the grant of {who}"),
        });
    }
}
