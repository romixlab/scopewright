//! The devices, a card each: its role and label to edit, what it is, where it stands, and its commands.

use crate::Asks;
use crate::guard::{self, Guards};
use crate::model::{Command, Label, Open, Shown, api_crate};
use crate::{sound, sources};
use egui::{Response, RichText, Ui};
use std::collections::BTreeSet;
use sw_api::sw_api_types::{ROLE_MAX, RoleOwned};
use sw_api::sw_data_api::{ModuleClickedOwned, NewModuleCallOwned};
use sw_api::sw_devices_api::{DeviceInfoOwned, DeviceRoute, DeviceState, LABEL_MAX};
use sw_module_menus::{Entry, Row, Runs, rows_ui};
use ve_theme::props::{Checkbox, Group, TextField, notice};
use ve_theme::{ActionButton, EmptyState, Tip, Tokens, Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// Why a command that goes by role is off for a device without one.
const NO_ROLE: &str = "This device has no role, and commands go to a role: type one in its Role field";
/// Why a command is off for a device that is gone.
const UNPLUGGED: &str = "This device is unplugged: plug it in again";
/// Why no module is called about a device.
const NOT_CONNECTED: &str = "This device is not connected here: press Connect first";
/// Why a command is off while another one runs.
const WORKING: &str = "The last command to this device is still on its way";
/// What Connect does.
const CONNECT: &str = "Opens it, so its commands and tracks work under its role. A view of the whole device opens with it; views of its parts have a button each";
/// Why a dedicated view does not open on a device that lacks its part.
const LEFT_OUT: &str = "This device does not have it: its firmware leaves it out";
/// Why no terminal opens on a device without a serial port.
const NO_PORT: &str = "This device has no serial port";
/// Why a device that is not open does not move.
const NOT_OPEN: &str = "Only a connected device moves: connect it first";
/// Why a device on its way between the routes does not move.
const NO_ROUTE: &str = "Its route is not known yet: it is on its way, or the session is newer than this panel";
/// The width of a device's role field.
const ROLE_WIDTH_POINTS: f32 = 90.0;
/// The width of a device's label field.
const LABEL_WIDTH_POINTS: f32 = 130.0;

/// "Devices": where they are looked for, and a card per device found; the sound cards have a group of their own
/// (`sound::section`).
pub(crate) fn devices(ui: &mut Ui, (shown, guards, entries): (&Shown, &mut Guards, &[Entry]), busy: &BTreeSet<String>, asks: &mut Asks) {
    sources::line(ui, &shown.sources, busy.contains(crate::DISCOVER_KEY), asks);
    if shown.devices.is_empty() {
        let out = EmptyState::new("No device found")
            .text("None is found where this app looks. Plug one in and it shows here.")
            .show(ui);
        debug_assert!(out.clicked.is_none(), "the empty device list offers no action");
        return;
    }
    let found: Vec<&DeviceInfoOwned> = shown.devices.iter().filter(|device| !sound::is_card(device)).collect();
    if found.is_empty() {
        return;
    }
    ui.section_header(
        format!("Found ({})", found.len()),
        "The devices found through the hub and directly, and the ones unplugged since they were found",
    );
    cards(ui, &found, (shown, guards, entries), busy, asks);
}

/// A card for each of `devices`.
pub(crate) fn cards(
    ui: &mut Ui,
    devices: &[&DeviceInfoOwned],
    (shown, guards, entries): (&Shown, &mut Guards, &[Entry]),
    busy: &BTreeSet<String>,
    asks: &mut Asks,
) {
    for device in devices {
        let working = busy.contains(device.key.0.as_str());
        ui.push_id(device.key.0.as_str(), |ui| card(ui, device, (shown, &mut *guards, entries), working, asks));
        ui.add_space(Tokens::of_ui(ui).space.s);
    }
}

fn card(ui: &mut Ui, device: &DeviceInfoOwned, (shown, guards, entries): (&Shown, &mut Guards, &[Entry]), working: bool, asks: &mut Asks) {
    let says = shown.says.get(device.key.0.as_str());
    Group::untitled().raised().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            names(ui, device, asks);
            standing(ui, device);
            if let Some(says) = says {
                guard::mark(ui, &says.protection);
            }
        });
        ui.horizontal_wrapped(|ui| identity(ui, device));
        mismatch(ui, device);
        ui.horizontal_wrapped(|ui| {
            commands(ui, device, shown, working, asks);
            modules(ui, device, entries);
        });
        if let Some(says) = says {
            guards.ui(ui, device.key.0.as_str(), says);
        }
    });
}

/// The role and the label, each in a field of its own: Enter or a click elsewhere sets it, Escape takes it back.
fn names(ui: &mut Ui, device: &DeviceInfoOwned, asks: &mut Asks) {
    let serial = device.serial.as_str();
    let role = device.role.as_ref().map_or("", |role| role.0.as_str());
    let typed = TextField::new(role)
        .label(format!("Role of {serial}"))
        .hint("no role")
        .tooltip(
            "The device's role in this session: what commands, agents and tracks name it by, such as pw0. 1 to 32 \
             letters, digits, '-' and '_'. A role another device has moves to this one",
        )
        .width(ROLE_WIDTH_POINTS)
        .id_salt(("role", serial))
        .trim()
        .show(ui)
        .committed;
    // An empty role is no name: the device keeps the one it has.
    if let Some(typed) = typed.filter(|typed| !typed.is_empty()) {
        match MaxLen::<_, ROLE_MAX>::new(typed.clone()) {
            Ok(role) => asks.send(device, Command::Bind(RoleOwned(role), device.key.clone()), format!("Naming {serial} {typed}")),
            Err(_) => asks.refuse(format!("{typed} is no role: a role has at most {ROLE_MAX} bytes")),
        }
    }
    let label = device.label.as_ref().map_or("", |label| label.as_str());
    let typed = TextField::new(label)
        .label(format!("Label of {serial}"))
        .hint("label")
        .tooltip("Your own words for this device, such as \"left bench\"; empty removes them")
        .width(LABEL_WIDTH_POINTS)
        .id_salt(("label", serial))
        .trim()
        .show(ui)
        .committed;
    if let Some(typed) = typed {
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
        DeviceState::Present => ("found", Tone::Neutral, "It is found and no program uses it"),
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
    if device.mismatch.is_some() {
        ui.badge(
            "versions differ",
            Tone::Warn,
            "This app cannot talk to the device's firmware: the text below says which of the two to update",
        );
    }
    let route = device.route.as_ref().map(|route| match route {
        DeviceRoute::Direct => ("direct", "How it is reached: the program that opened it holds it itself"),
        DeviceRoute::Hub => ("through the hub", "How it is reached: the hub holds it, and several programs may use it at once"),
        DeviceRoute::Unknown(_) => ("route unknown", "The session is newer than this panel and told a route it does not know"),
    });
    if let Some((said, about)) = route {
        Tip::new("Route").text(about).show(ui.muted_label(said));
    }
    if let Some(holder) = &device.holder {
        let held = ui.muted_label(format!("held by {}", holder.as_str()));
        Tip::new("Held by").text("The program that has this device now").show(held);
    }
}

/// Why this app cannot talk to the firmware, and what to do; it stays until a connection succeeds (DEV-36).
fn mismatch(ui: &mut Ui, device: &DeviceInfoOwned) {
    if let Some(mismatch) = &device.mismatch {
        let shown = notice(ui, Tone::Warn, mismatch.to_string());
        Tip::new("Versions differ")
            .text("Found as the device was last connected. After the update, Connect tries again")
            .show(shown);
    }
}

/// What the device is: product, serial number, firmware, API, and where it is plugged in.
fn identity(ui: &mut Ui, device: &DeviceInfoOwned) {
    Tip::new("Product")
        .text("The product, as the device names itself")
        .show(ui.strong(device.product.as_str()));
    // An empty label in a wrapped row puts the next one back at its start, over the product. A page's device has none.
    if !device.serial.as_str().is_empty() {
        Tip::new("Serial number")
            .text("It tells this device from others of its kind")
            .show(ui.label(RichText::new(device.serial.as_str()).monospace()));
    }
    let (firmware, about) = match &device.firmware {
        Some(firmware) => (ui.label(firmware.as_str()), "The firmware it runs: name, version and commit"),
        None => (ui.muted_label("firmware not read"), "The device tells its firmware once this app connects to it"),
    };
    Tip::new("Firmware").text(about).show(firmware);
    if !device.api.as_str().is_empty() {
        Tip::new("API")
            .text("The WireWeaver API it speaks, with its version")
            .show(ui.muted_label(device.api.as_str()));
    }
    if !device.location.as_str().is_empty() {
        Tip::new("Place").text("Where it is plugged in").show(ui.muted_label(device.location.as_str()));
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

/// Identify, Connect or Disconnect or a sound card's Record, Open API, the dedicated views of its API, and the pin.
fn commands(ui: &mut Ui, device: &DeviceInfoOwned, shown: &Shown, working: bool, asks: &mut Asks) {
    let why_not = why_off(device, working);
    if button(ui, "Identify", "Blinks its LEDs so you find it on the bench", why_not).clicked() {
        send(device, asks, Command::Identify, "Identifying");
    }
    connection(ui, device, why_not, asks);
    let help = "Opens a tab with its whole API: call its methods, read and write its properties, watch its streams";
    if button(ui, "Open API", help, why_not).clicked() {
        send(device, asks, |role| Command::Open(Open::Api(role)), "Opening the API of");
    }
    // a sound card's view is the Record panel
    let views = sw_panels::views_of_crate(api_crate(device)).filter(|_| !sound::is_card(device));
    for view in views {
        let help = format!("Opens its dedicated view, connecting it first. {}", view.about);
        let why_not = why_not.or_else(|| shown.lacks(device, view.kind).then_some(LEFT_OUT));
        if button(ui, view.title(), &help, why_not).clicked() {
            let what = format!("Opening {} of", view.title());
            send(device, asks, |role| Command::Open(Open::View(role, view.kind)), &what);
        }
    }
    terminal(ui, device, shown, why_not);
    moving(ui, device, why_not, asks);
    keep_role(ui, device, shown, why_not, asks);
    if working {
        Tip::new("Working").text(WORKING).show(ui.muted_label("working…"));
    }
}

/// Modules: the entries that modules have for a device of this API. There while a module has one for it.
fn modules(ui: &mut Ui, device: &DeviceInfoOwned, entries: &[Entry]) {
    let row = |entry| {
        Some(Row {
            off: not_callable(device),
            ..Row::on_device(entry, api_crate(device))?
        })
    };
    let rows: Vec<Row<'_>> = entries.iter().filter_map(row).collect();
    if rows.is_empty() {
        return;
    }
    let menu = ui.menu_button("Modules", |ui| rows_ui(ui, &rows));
    // no other work of a module takes a device, so all others are off
    if let (Some(Runs::Call(entry)), Some(role)) = (menu.inner.flatten().and_then(Entry::runs), &device.role) {
        let on = ModuleClickedOwned::Device { role: role.clone() };
        sw_module_menus::ask_call(ui.ctx(), NewModuleCallOwned { entry, on });
    }
    Tip::new("Modules").text("What the modules in use offer for this device").show(menu.response);
}

/// Why no module can be called about `device`; `None` when one can.
fn not_callable(device: &DeviceInfoOwned) -> Option<&'static str> {
    if device.role.is_none() {
        Some(NO_ROLE)
    } else {
        (device.state != DeviceState::Open).then_some(NOT_CONNECTED)
    }
}

/// Sends `command` for the role of `device`, said in words as `what`; nothing for a device without a role.
fn send(device: &DeviceInfoOwned, asks: &mut Asks, command: impl FnOnce(RoleOwned) -> Command, what: &str) {
    if let Some(role) = &device.role {
        asks.send(device, command(role.clone()), format!("{what} {}", role.0.as_str()));
    }
}

/// Connect while `device` is closed and Disconnect while it is open. A sound card has Record in place of Connect, which
/// stays while it is open.
fn connection(ui: &mut Ui, device: &DeviceInfoOwned, why_not: Option<&str>, asks: &mut Asks) {
    let is_open = device.state == DeviceState::Open;
    if sound::is_card(device) {
        record(ui, device, why_not, asks);
    } else if !is_open && button(ui, "Connect", CONNECT, why_not).clicked() {
        send(device, asks, |role| Command::Connect { role, opens_view: true }, "Connecting");
    }
    let help = "Closes it: its commands and tracks stop, and other programs may take it";
    if is_open && button(ui, "Disconnect", help, why_not).clicked() {
        send(device, asks, Command::Disconnect, "Disconnecting");
    }
}

/// Open terminal: asks the app for a terminal on the device's serial port (UART-5). The terminal finds the port, and offers
/// the choice where there are several; it connects the device first. A sound card has none.
fn terminal(ui: &mut Ui, device: &DeviceInfoOwned, shown: &Shown, why_not: Option<&str>) {
    if sound::is_card(device) {
        return;
    }
    let help = "Opens a terminal on its serial port, connecting it first: what you type goes to it, with the line settings used last";
    let lacks = shown.lacks(device, sw_terminal_ask::TERMINAL).then_some(NO_PORT);
    let is_clicked = button(ui, "Open terminal", help, sw_terminal_ask::why_no_terminal().or(why_not).or(lacks)).clicked();
    if let (true, Some(role)) = (is_clicked, &device.role) {
        let ask = sw_terminal_ask::TerminalAsk { role: role.0.as_str().to_owned(), port: String::new() };
        sw_terminal_ask::ask_for_terminal(ui.ctx(), ask);
    }
}

/// Record of a sound card: connects it unless it is open, and asks the app for the Record panel at its input. It starts
/// no recording (REC-20).
fn record(ui: &mut Ui, device: &DeviceInfoOwned, why_not: Option<&str>, asks: &mut Asks) {
    let help = "Connects it, which may open the card for a moment to ask its rates, and opens the Record panel at its input. Nothing records until you press Record there";
    if !button(ui, "Record", help, why_not).clicked() {
        return;
    }
    if device.state != DeviceState::Open {
        send(device, asks, |role| Command::Connect { role, opens_view: false }, "Connecting");
    }
    if let Some(role) = &device.role {
        sound::ask_to_record(ui.ctx(), role.clone());
    }
}

/// The move to the other route: into the hub from direct, out of it from the hub (DEV-9).
fn moving(ui: &mut Ui, device: &DeviceInfoOwned, why_not: Option<&str>, asks: &mut Asks) {
    let open = device.state == DeviceState::Open;
    let (text, to, help, off) = match device.route {
        Some(DeviceRoute::Hub) if open => (
            "Move direct",
            DeviceRoute::Direct,
            "Takes it from the hub so this app holds it alone; refused while other programs use it through the hub",
            None,
        ),
        Some(DeviceRoute::Unknown(_)) | None if open => ("Move to hub", DeviceRoute::Hub, "", Some(NO_ROUTE)),
        _ => (
            "Move to hub",
            DeviceRoute::Hub,
            "Hands it to the WireWeaver hub, which starts if it does not run: other programs may then use it too",
            (!open).then_some(NOT_OPEN),
        ),
    };
    if button(ui, text, help, why_not.or(off)).clicked()
        && let Some(role) = &device.role
    {
        let what = format!("{text} {}", role.0.as_str());
        asks.send(device, Command::Move(role.clone(), to), what);
    }
}

/// The pin: whether the role stays with this serial number.
fn keep_role(ui: &mut Ui, device: &DeviceInfoOwned, shown: &Shown, why_not: Option<&str>, asks: &mut Asks) {
    let role = device.role.as_ref();
    let name = role.map_or("", |role| role.0.as_str());
    let mut pinned = shown.roles.iter().any(|bound| Some(&bound.role) == role && bound.pinned);
    let help = format!("Keeps the role {name} for this serial number; off, it takes any {}", device.product.as_str());
    let pin = ui.add(Checkbox::new(&mut pinned, "Keep role").tooltip(help).disabled_because(why_not));
    if let (true, Some(role)) = (pin.clicked(), role) {
        asks.send(device, Command::Pin(role.clone(), pinned), format!("Pinning {name}"));
    }
}

/// A button, off while `why_not` gives a reason.
fn button(ui: &mut Ui, text: &str, help: &str, why_not: Option<&str>) -> Response {
    ui.add(ActionButton::new(text, help).disabled_because(why_not))
}
