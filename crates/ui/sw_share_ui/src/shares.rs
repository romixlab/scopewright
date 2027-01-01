//! The links of this PC: how each stands, who asks and who looks, and what ends them.

use crate::model::Act;
use crate::words;
use egui::{Role, Ui, WidgetInfo};
use sw_panels::{shown, shown_name};
use sw_share_api::{GuestPresence, GuestViewOwned, GuestWay, ShareId, SharePhase, ShareViewOwned};
use ve_basics::fold_rest;
use ve_theme::props::{Group, Switch, notice};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// The switch of a link: whether its guests see each other.
const TOGETHER: &str = "Guests see each other";

/// The links `shares`, the newest first, those that ended under a fold.
pub(crate) fn ui(ui: &mut Ui, shares: &[ShareViewOwned], acts: &mut Vec<Act>) {
    let (live, ended): (Vec<_>, Vec<_>) = shares.iter().rev().partition(|share| share.phase == SharePhase::Live);
    ui.horizontal(|ui| {
        let none = live.is_empty().then_some("No link lives");
        let end = ActionButton::new("End all links", "Ends every link of this PC and cuts every guest at once");
        if ui.add(end.danger().disabled_because(none)).clicked() {
            acts.push(Act::EndAll);
        }
    });
    for share in live {
        ui.push_id(("share", share.id.0), |ui| live_ui(ui, share, acts));
    }
    if !ended.is_empty() {
        let head = if ended.len() == 1 {
            "1 link that ended".to_owned()
        } else {
            format!("{} links that ended", ended.len())
        };
        fold_rest(ui, "shares_ended", head, |ui| {
            for share in ended {
                let how = if share.phase == SharePhase::Expired {
                    "its time ran out"
                } else {
                    "ended"
                };
                ui.muted_label(format!("{}: {how}, {} sent", shown_name(&share.title), words::bytes(share.sent)));
            }
        });
    }
}

/// A link that lives.
fn live_ui(ui: &mut Ui, share: &ShareViewOwned, acts: &mut Vec<Act>) {
    Group::new(shown_name(&share.title)).tooltip("The project this link shows").show(ui, |ui| {
        ui.horizontal_wrapped(|ui| facts(ui, share));
        ui.horizontal(|ui| {
            let copy = "Puts the link on the clipboard. Whoever has it may ask to look, so give it only to those you mean";
            if ui.add(ActionButton::new("Copy link", copy)).clicked() {
                acts.push(Act::Copy(share.id));
            }
            let end = "Ends this link for good and cuts its guests at once";
            if ui.add(ActionButton::new("End", end).danger()).clicked() {
                acts.push(Act::End(share.id));
            }
        });
        let mut is_together = share.together;
        let about = "Each guest sees the names of the others, where they point and what they select. Off, each sees you alone";
        if ui.add(Switch::new(&mut is_together, TOGETHER).tooltip(about)).clicked() {
            acts.push(Act::Together(share.id, is_together));
        }
        if let Some(trouble) = &share.trouble {
            notice(ui, Tone::Crit, shown(trouble));
        }
        if share.guests.is_empty() {
            ui.muted_label("Nobody asked to look yet.");
        }
        for guest in share.guests.iter() {
            ui.push_id(("guest", guest.id.0), |ui| ui.horizontal_wrapped(|ui| guest_ui(ui, share.id, guest, acts)));
        }
    });
}

/// How the link stands.
fn facts(ui: &mut Ui, share: &ShareViewOwned) {
    let left = share.left.map_or("until you end it".to_owned(), |left| format!("{} left", words::time(left)));
    Tip::new("Time left").text("When the link ends by itself").show(ui.label(left));
    if share.kept {
        ui.badge("goes on after a restart", Tone::Neutral, "The link comes back when Scopewright starts again");
    }
    let (relay, about) = match &share.relay {
        Some(relay) => (format!("relay {}", shown(relay)), "Where the two PCs find each other. It cannot read what is sent"),
        None => ("no relay".to_owned(), "Only a PC that reaches this one directly can look"),
    };
    Tip::new("Relay").text(about).show(ui.muted_label(relay));
    let sent = ui.muted_label(format!("{} sent", words::bytes(share.sent)));
    Tip::new("Sent").text("What all guests of this link were sent").show(sent);
    if share.turned_away > 0 {
        let away = ui.muted_label(format!("{} turned away", share.turned_away));
        Tip::new("Turned away")
            .text("Those who had the link and found no free place: the settings share.guests_max and share.asking_max")
            .show(away);
    }
}

/// Draws `button`, called `name` for a screen reader, which tells the buttons of two guests apart by it; whether it was clicked.
fn named(ui: &mut Ui, button: ActionButton, name: &str) -> bool {
    let response = ui.add(button);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    response.clicked()
}

/// A guest: who it says it is, how it stands, and what the person may do about it.
fn guest_ui(ui: &mut Ui, share: ShareId, guest: &GuestViewOwned, acts: &mut Vec<Act>) {
    let name = shown_name(&guest.name);
    let calls = ui.strong(format!("calls themselves “{name}”"));
    Tip::new("Name")
        .text("The guest typed this name. Nothing proves it: ask them if you are not sure")
        .show(calls);
    let key = ui.monospace(shown_name(&guest.key));
    Tip::new("Key")
        .text("The start of the key the guest's app made for this link: it tells two guests of one name apart")
        .show(key);
    if guest.presence == GuestPresence::Asks {
        ui.badge(
            format!("asks, for {}", words::time(guest.since)),
            Tone::Warn,
            "Waits for your answer and sees nothing yet",
        );
        let yes = ActionButton::new(
            "Let in",
            "Shows this guest the whole project file, with everything in it, until you end the guest or the link",
        );
        if named(ui, yes, &format!("Let {name} in")) {
            acts.push(Act::Answer(share, guest.id, true));
        }
        let no = ActionButton::new("Refuse", "The guest learns only that it was refused, and cannot ask again with the same app");
        if named(ui, no, &format!("Refuse {name}")) {
            acts.push(Act::Answer(share, guest.id, false));
        }
        return;
    }
    match guest.presence {
        GuestPresence::Looks => ui.badge("looks", Tone::Good, "Is connected and may read the project"),
        _ => ui.badge("away", Tone::Neutral, "Was let in and is not connected; may come back until the link ends"),
    };
    let (way, about) = match guest.way {
        GuestWay::Direct => ("direct", "From PC to PC: each learns the other's IP address"),
        GuestWay::Relay => ("over the relay", "The two PCs do not reach each other directly"),
        GuestWay::NotKnown | GuestWay::Unknown(_) => ("way not known", "How the guest is connected is not told yet"),
    };
    Tip::new("Way").text(about).show(ui.muted_label(way));
    let sent = ui.muted_label(format!("{} sent", words::bytes(guest.sent)));
    Tip::new("Sent").text("What this guest was sent").show(sent);
    let end = ActionButton::new(
        "End",
        "Cuts this guest at once. The guest cannot come back with the same app, but may ask again as a newcomer",
    );
    if named(ui, end, &format!("End {name}")) {
        acts.push(Act::EndGuest(share, guest.id));
    }
}
