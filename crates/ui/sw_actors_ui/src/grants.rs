//! The grants in force, each with its Revoke.

use crate::model::{Command, Shown};
use crate::{Ask, actors, approvals, text};
use egui::Ui;
use sw_api::sw_api_types::{GrantOwned, SessionTime};
use ve_theme::{Tip, UiExt as _};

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
    Tip::new("Device")
        .text("The devices the grant covers")
        .show(ui.label(text::device(&grant.spec.device)));
    approvals::effects(ui, grant.spec.effects);
    let project = ui.muted_label(format!("in {}", sw_panels::shown(grant.project.as_str())));
    Tip::new("Project")
        .text("The project the grant counts in; it ends when that project closes")
        .show(project);
    let by = text::actor_name(&shown.actors, grant.by);
    let ends = ui.muted_label(format!("{}, by {by}", text::grant_end(grant.spec.ends, now)));
    Tip::new("Grant").text("How long the grant lasts, and who gave it").show(ends);
    // spirit-level: allow(ui-destructive-unconfirmed) revoking only narrows what an agent may do; its next such call asks again
    let revoke = ui.button("Revoke");
    let revoke = Tip::new("Revoke")
        .text("Ends the grant: the actor's next such call follows the policy again")
        .show(revoke);
    if revoke.clicked() {
        let who = text::actor_name(&shown.actors, grant.spec.actor);
        asks.push(Ask {
            command: Command::Revoke(grant.id),
            what: format!("Revoke the grant of {who}"),
        });
    }
}
