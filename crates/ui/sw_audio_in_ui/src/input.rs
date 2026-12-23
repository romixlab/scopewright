//! The input fold: the endpoint, its USB identity, its driver, the role that keeps it and its id.

use crate::look::{self, mono, row};
use crate::place;
use crate::view::{Asked, View};
use egui::{RichText, Ui};
use eventfull_audio_in::Presence;
use sw_audio_in::{Card, words};
use ve_theme::{Tip, Tone, UiExt as _};

/// The input fold of `card`; one line while `live` (recording or just stopped).
pub(crate) fn fold(ui: &mut Ui, view: &View, card: &Card, live: bool, asked: &mut Option<Asked>) {
    let endpoint = &card.probe.endpoint;
    let usb = endpoint.usb.as_ref().map(ToString::to_string);
    let summary = if live {
        let mut parts = vec![format!("{} · {}", endpoint.name, endpoint.device)];
        parts.extend(usb.as_deref().map(words::usb_tail));
        parts.extend(endpoint.driver.as_ref().map(|driver| driver.service.clone()));
        parts.join(" · ")
    } else {
        String::new()
    };
    let kept = view.card().is_none();
    look::fold(
        ui,
        "input",
        live,
        |ui| look::title(ui, "Input", &summary, "The endpoint this role records"),
        |ui| {
            if kept {
                waits(ui, view, card, asked);
                return;
            }
            row(ui, "Endpoint", |ui| {
                ui.label(endpoint.name.as_str());
                let default = if endpoint.default {
                    " · the system's default capture endpoint"
                } else {
                    ""
                };
                ui.muted_label(format!("of {} · {}{default}", endpoint.device, presence(endpoint.presence)));
            });
            row(ui, "USB", |ui| match &endpoint.usb {
                Some(device) => {
                    ui.label(mono(device.id.to_string()));
                    ui.muted_label(device.serial.as_ref().map_or_else(|| "no serial".to_owned(), |serial| format!("serial {serial}")));
                    if let Some(path) = &device.path {
                        ui.muted_label("port");
                        Tip::new("Port")
                            .text("The port's location path: another port is a new identity")
                            .show(ui.label(mono(path.to_string())));
                    }
                }
                None => {
                    ui.muted_label("not a USB device, or the backend did not say");
                }
            });
            row(ui, "Driver", |ui| match &endpoint.driver {
                Some(driver) => {
                    ui.label(driver.service.as_str());
                    ui.muted_label(format!("{} · {} · {}", driver.description, driver.provider, driver.version));
                }
                None => {
                    ui.muted_label("not read");
                }
            });
            row(ui, "Role", |ui| {
                ui.label(format!("{} keeps {} of", view.role, endpoint.name));
                let identity = usb.as_deref().map_or_else(|| endpoint.device.clone(), words::usb_tail);
                usb_identity(ui, identity, usb.as_deref());
            });
            moves(ui, view, asked);
            row(ui, "Id", |ui| {
                Tip::new("Endpoint id")
                    .text("The system's id of the endpoint")
                    .show(ui.label(mono(endpoint.id.as_str()).small()))
            });
        },
    );
}

/// The short `identity` of a USB device, all of it, `usb`, in its card.
fn usb_identity(ui: &mut Ui, identity: String, usb: Option<&str>) {
    let shown = ui.label(mono(identity));
    if let Some(usb) = usb {
        Tip::new("USB identity").text(usb).show(shown);
    }
}

/// What a role whose device is gone waits for: the endpoint as last seen, that it is not here, and that the role
/// keeps its settings.
fn waits(ui: &mut Ui, view: &View, card: &Card, asked: &mut Option<Asked>) {
    let endpoint = &card.probe.endpoint;
    let usb = endpoint.usb.as_ref().map(ToString::to_string);
    row(ui, "Waits for", |ui| {
        ui.label(format!("{} of {} ·", endpoint.name, endpoint.device));
        let identity = usb.as_deref().map_or_else(|| endpoint.id.clone(), words::usb_tail);
        usb_identity(ui, identity, usb.as_deref());
    });
    row(ui, "Now", |ui| {
        look::toned(ui, Tone::Crit, RichText::new("not on this computer"));
        if usb.is_some() {
            ui.muted_label("· no endpoint with that USB identity");
        }
    });
    row(ui, "Role", |ui| {
        ui.label(format!("{} is kept: settings, setup and takes stay with it", view.role));
    });
    moves(ui, view, asked);
}

/// The row that binds the role to another endpoint.
fn moves(ui: &mut Ui, view: &View, asked: &mut Option<Asked>) {
    row(ui, "", |ui| {
        place::bind(ui, view, asked);
        place::hint(ui);
    });
}

/// Whether the endpoint is there, in a few words.
fn presence(presence: Presence) -> &'static str {
    match presence {
        Presence::Active => "present",
        Presence::Disabled => "turned off",
        Presence::NotPresent => "not connected",
        Presence::Unplugged => "unplugged",
        Presence::Unknown(_) => "in a state of a newer wire revision",
    }
}
