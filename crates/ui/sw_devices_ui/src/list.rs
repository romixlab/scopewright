//! The devices, a card each: its role and label to edit, what it is, where it stands, and its commands.

use crate::Asks;
use crate::edit::{Draft, Field};
use crate::model::{Command, Label, Shown};
use egui::{Button, CornerRadius, Frame, Margin, Response, RichText, Stroke, Ui};
use std::collections::BTreeSet;
use sw_api::sw_api_types::{ROLE_MAX, RoleOwned};
use sw_api::sw_devices_api::{DeviceInfoOwned, DeviceRoute, DeviceState, LABEL_MAX};
use ve_theme::{Tokens, Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// Why a command that goes by role is off for a device without one.
const NO_ROLE: &str = "This device has no role, and commands go to a role: type one in its Role field";
/// Why a command is off for a device that is gone.
const UNPLUGGED: &str = "This device is unplugged: plug it in again";
/// Why a command is off while another one runs.
const WORKING: &str = "The last command to this device is still on its way";

/// "Devices": a card per device the hub finds.
pub(crate) fn devices(ui: &mut Ui, shown: &Shown, busy: &BTreeSet<String>, draft: &mut Draft, asks: &mut Asks) {
    if shown.devices.is_empty() {
        ui.strong("No device found");
        ui.muted_label("The WireWeaver hub runs and finds none. Plug one in and it shows here.");
        return;
    }
    ui.section_header(
        format!("Found ({})", shown.devices.len()),
        "The devices the WireWeaver hub finds, and the ones unplugged since it started",
    );
    for device in &shown.devices {
        let working = busy.contains(device.key.0.as_str());
        ui.push_id(device.key.0.as_str(), |ui| card(ui, device, shown, working, draft, asks));
        ui.add_space(Tokens::of_ui(ui).space.s);
    }
}

fn card(ui: &mut Ui, device: &DeviceInfoOwned, shown: &Shown, working: bool, draft: &mut Draft, asks: &mut Asks) {
    let t = Tokens::of_ui(ui);
    Frame::new()
        .fill(t.colors.surface_raised)
        .stroke(Stroke::new(t.stroke.thin, t.colors.line))
        .corner_radius(CornerRadius::same(t.radius.m))
        .inner_margin(Margin::same(t.space.m as i8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                names(ui, device, draft, asks);
                standing(ui, device);
            });
            ui.horizontal_wrapped(|ui| identity(ui, device));
            ui.horizontal_wrapped(|ui| commands(ui, device, shown, working, asks));
        });
}

/// The role and the label, each in a field of its own.
fn names(ui: &mut Ui, device: &DeviceInfoOwned, draft: &mut Draft, asks: &mut Asks) {
    let serial = device.serial.as_str();
    let field = Field {
        name: format!("Role of {serial}"),
        hint: "no role",
        help: "The device's role in this session: what commands, agents and tracks name it by, such as pw0. 1 to 32 \
               letters, digits and '-'. A role another device has moves to this one",
        width: 90.0,
    };
    let role = device.role.as_ref().map_or("", |role| role.0.as_str());
    // An empty role is no name: the device keeps the one it has.
    if let Some(typed) = draft.field(ui, role, &field).filter(|typed| !typed.is_empty()) {
        match MaxLen::<_, ROLE_MAX>::new(typed.clone()) {
            Ok(role) => asks.send(device, Command::Bind(RoleOwned(role), device.key.clone()), format!("Naming {serial} {typed}")),
            Err(_) => asks.refuse(format!("{typed} is no role: a role has at most {ROLE_MAX} bytes")),
        }
    }
    let field = Field {
        name: format!("Label of {serial}"),
        hint: "label",
        help: "Your own words for this device, such as \"left bench\"; empty removes them",
        width: 130.0,
    };
    let label = device.label.as_ref().map_or("", |label| label.as_str());
    if let Some(typed) = draft.field(ui, label, &field) {
        let text = (!typed.is_empty()).then(|| Label::new(typed)).transpose();
        match text {
            Ok(text) => asks.send(device, Command::Label(device.key.clone(), text), format!("Labelling {serial}")),
            Err(_) => asks.refuse(format!("The label of {serial} stays: a label has at most {LABEL_MAX} bytes")),
        }
    }
}

/// Where the device stands, how it is reached, and who has it.
fn standing(ui: &mut Ui, device: &DeviceInfoOwned) {
    let (text, tone, help) = match device.state {
        DeviceState::Present => ("found", Tone::Neutral, "The hub sees it and no program here uses it"),
        DeviceState::Open => ("connected", Tone::Good, "This app has it open; its commands and tracks work"),
        DeviceState::Busy => ("in use", Tone::Warn, "Another program has it; Connect asks for it"),
        DeviceState::Gone => ("unplugged", Tone::Neutral, "It was found and is gone; it shows again when plugged in"),
        DeviceState::Unknown(_) => (
            "state unknown",
            Tone::Warn,
            "The session is newer than this panel and told a state it does not know",
        ),
    };
    ui.badge(text, tone, help);
    match device.route {
        Some(DeviceRoute::Direct) => {
            ui.muted_label("direct")
                .on_hover_text("How it is reached: the program that opened it holds it itself");
        }
        Some(DeviceRoute::Hub) => {
            ui.muted_label("through the hub")
                .on_hover_text("How it is reached: the hub holds it, and several programs may use it at once");
        }
        Some(DeviceRoute::Unknown(_)) => {
            ui.muted_label("route unknown")
                .on_hover_text("The session is newer than this panel and told a route it does not know");
        }
        None => {}
    }
    if let Some(holder) = &device.holder {
        ui.muted_label(format!("held by {}", holder.as_str()))
            .on_hover_text("The program that has this device now");
    }
}

/// What the device is: product, serial number, firmware, API, and where it is plugged in.
fn identity(ui: &mut Ui, device: &DeviceInfoOwned) {
    ui.strong(device.product.as_str()).on_hover_text("The product, as the device names itself");
    ui.label(RichText::new(device.serial.as_str()).monospace()).on_hover_text("The serial number");
    match &device.firmware {
        Some(firmware) => ui.label(firmware.as_str()).on_hover_text("The firmware it runs: name, version and commit"),
        None => ui
            .muted_label("firmware not read")
            .on_hover_text("The device tells its firmware once this app connects to it"),
    };
    if !device.api.as_str().is_empty() {
        ui.muted_label(device.api.as_str()).on_hover_text("The WireWeaver API it speaks, with its version");
    }
    if !device.location.as_str().is_empty() {
        ui.muted_label(device.location.as_str()).on_hover_text("Where it is plugged in");
    }
}

/// Why the commands of `device` are off now.
fn why_off(device: &DeviceInfoOwned, working: bool) -> Option<&'static str> {
    if device.state == DeviceState::Gone {
        Some(UNPLUGGED)
    } else if device.role.is_none() {
        Some(NO_ROLE)
    } else {
        working.then_some(WORKING)
    }
}

/// Identify, Connect or Disconnect, Open API, and the pin.
fn commands(ui: &mut Ui, device: &DeviceInfoOwned, shown: &Shown, working: bool, asks: &mut Asks) {
    let why_not = why_off(device, working);
    let mut send = |command: fn(RoleOwned) -> Command, what: &str| {
        if let Some(role) = &device.role {
            asks.send(device, command(role.clone()), format!("{what} {}", role.0.as_str()));
        }
    };
    if button(ui, "Identify", "Blinks its LEDs so you find it on the bench", why_not).clicked() {
        send(Command::Identify, "Identifying");
    }
    if device.state == DeviceState::Open {
        let help = "Closes it: its commands and tracks stop, and other programs may take it";
        if button(ui, "Disconnect", help, why_not).clicked() {
            send(Command::Disconnect, "Disconnecting");
        }
    } else if button(ui, "Connect", "Opens it, so its commands and tracks work under its role", why_not).clicked() {
        send(Command::Connect, "Connecting");
    }
    let help = "Opens a tab with its whole API: call its methods, read and write its properties, watch its streams";
    if button(ui, "Open API", help, why_not).clicked() {
        send(Command::OpenApi, "Opening the API of");
    }
    keep_role(ui, device, shown, why_not, asks);
    if working {
        ui.muted_label("working…").on_hover_text(WORKING);
    }
}

/// The pin: whether the role stays with this serial number.
fn keep_role(ui: &mut Ui, device: &DeviceInfoOwned, shown: &Shown, why_not: Option<&str>, asks: &mut Asks) {
    let role = device.role.as_ref();
    let name = role.map_or("", |role| role.0.as_str());
    let mut pinned = shown.roles.iter().any(|bound| Some(&bound.role) == role && bound.pinned);
    let help = format!("Keeps the role {name} for this serial number; off, it takes any {}", device.product.as_str());
    let pin = ui
        .add_enabled_ui(why_not.is_none(), |ui| ui.check(&mut pinned, "Keep role"))
        .inner
        .on_hover_text(help)
        .on_disabled_hover_text(why_not.unwrap_or_default());
    if let (true, Some(role)) = (pin.clicked(), role) {
        asks.send(device, Command::Pin(role.clone(), pinned), format!("Pinning {name}"));
    }
}

/// A button, off while `why_not` gives a reason.
fn button(ui: &mut Ui, text: &str, help: &str, why_not: Option<&str>) -> Response {
    ui.add_enabled(why_not.is_none(), Button::new(text))
        .on_hover_text(help)
        .on_disabled_hover_text(why_not.unwrap_or_default())
}
