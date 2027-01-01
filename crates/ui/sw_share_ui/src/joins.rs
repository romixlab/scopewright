//! The links of other PCs opened here: how each stands, what to do about one that did not open, Show and Leave.

use crate::model::Act;
use egui::Ui;
use sw_panels::{shown, shown_name};
use sw_share_api::{JoinStateOwned, JoinViewOwned};
use ve_theme::props::{Group, notice};
use ve_theme::{ActionButton, Tone, UiExt as _};

/// What a refusal means. The other PC never says more, so that somebody who tries links learns nothing.
const REFUSED: &str = "The other PC refused. It does not say why: the link may be wrong, ended or expired, or its owner said no. Ask the \
                       owner for a new link.";
const ENDED: &str = "The owner ended this. What is on the screen stays until you leave; nothing more comes. Ask the owner for a new link \
                     to go on.";

/// The links `joins`, the newest first.
pub(crate) fn ui(ui: &mut Ui, joins: &[JoinViewOwned], acts: &mut Vec<Act>) {
    ui.section_header("Projects of other PCs", "What you look at by a link: File, Open link… opens one");
    if joins.is_empty() {
        ui.muted_label("None. File, Open link… takes a link that somebody gave you.");
    }
    for join in joins.iter().rev() {
        ui.push_id(("join", join.id.0), |ui| join_ui(ui, join, acts));
    }
}

fn join_ui(ui: &mut Ui, join: &JoinViewOwned, acts: &mut Vec<Act>) {
    let title = if join.title.is_empty() {
        "A link of another PC".to_owned()
    } else {
        shown_name(&join.title)
    };
    Group::new(title).tooltip("The project, as the other PC calls it").show(ui, |ui| {
        state_ui(ui, join);
        ui.horizontal(|ui| {
            let show = ActionButton::new("Show", "Opens the project here in a tab of its own, to look at only");
            if ui.add(show.disabled_because(why_not_shown(join))).clicked() {
                acts.push(Act::Show(join.id));
            }
            let leave = "Closes the project here, ends the connection and removes what was read of the project from this PC";
            if ui.add(ActionButton::new("Leave", leave)).clicked() {
                acts.push(Act::Leave(join.id));
            }
        });
    });
}

/// How the link stands.
fn state_ui(ui: &mut Ui, join: &JoinViewOwned) {
    match &join.state {
        JoinStateOwned::Connecting => ui.badge("connecting", Tone::Neutral, "The other PC is being reached"),
        JoinStateOwned::WaitsForYes => ui.badge("waits for the owner", Tone::Warn, "The owner is asked whether you may look"),
        JoinStateOwned::Opening => ui.badge("opening", Tone::Neutral, "The owner said yes: the project's files are looked up"),
        JoinStateOwned::Ready => {
            let (word, means) = ready(join.session.is_some());
            ui.badge(word, Tone::Good, means)
        }
        JoinStateOwned::Refused => notice(ui, Tone::Crit, REFUSED),
        JoinStateOwned::EndedByOwner => notice(ui, Tone::Warn, ENDED),
        JoinStateOwned::Failed { reason } => notice(ui, Tone::Crit, shown(reason)),
        JoinStateOwned::Unknown(_) => notice(ui, Tone::Neutral, "This version does not know how the link stands"),
    };
}

/// The word and the meaning of a link the owner said yes to, with its project open here or not.
fn ready(is_open: bool) -> (&'static str, &'static str) {
    if is_open {
        ("open", "The project is open here, and follows the other PC")
    } else {
        ("ready", "The owner said yes")
    }
}

/// Why the project cannot be opened now; `None` where it can.
fn why_not_shown(join: &JoinViewOwned) -> Option<&'static str> {
    match (&join.state, join.session) {
        (_, Some(_)) => Some("The project is open already: its tab shows it"),
        (JoinStateOwned::Ready, None) => None,
        _ => Some("There is nothing to show: the owner has not let you in, or ended it"),
    }
}
