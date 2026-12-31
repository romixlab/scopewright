//! Where the devices are looked for (DEV-8): the hub, while it runs, and the sources this app reads itself; Discover
//! starts the search of the local network where it waits for it (DEV-18). The sound cards of this PC (DEV-19) are one
//! of them, off with the reason where no backend serves them, and so are its serial ports (UART-4). In a browser every source is off, and says so.

use crate::Asks;
use egui::Ui;
use sw_api::sw_devices_api::{DeviceSourcesOwned, SerialPortsOwned, SoundCardsOwned};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// Why debug probes are not searched by this app (DEV-16).
pub(crate) const NO_RTT: &str = "RTT devices show only through a running hub: this app does not search debug probes itself";

/// Whether the app runs in a web browser, whose page reaches no hub, USB device, network search or debug probe.
const WEB: bool = cfg!(target_arch = "wasm32");

/// `native`, or `web` in a browser.
const fn off(native: &'static str, web: &'static str) -> &'static str {
    if WEB { web } else { native }
}

/// One source: its badge, its tone while on, and what its tooltip says on and off.
struct Source {
    name: &'static str,
    on: bool,
    tone: Tone,
    help: &'static str,
    why_off: &'static str,
}

/// What Discover does.
const DISCOVER_HELP: &str = "Searches the local network for WireWeaver devices from now on. On Windows the firewall may \
                             ask whether this app may use the network";

/// "Looked for on", then a badge per source and Discover; a source that is off is drawn off and its tooltip says why.
/// `starting` is true while a Discover is on its way.
pub(crate) fn line(ui: &mut Ui, sources: &DeviceSourcesOwned, starting: bool, asks: &mut Asks) {
    ui.horizontal_wrapped(|ui| {
        Tip::new("Looked for on")
            .text("Where this app looks for devices; the list follows each of them live")
            .show(ui.muted_label("Looked for on"));
        for source in all(sources) {
            let (tone, help) = if source.on {
                (source.tone, source.help)
            } else {
                (Tone::Off, source.why_off)
            };
            ui.badge(source.name, tone, help);
        }
        sound(ui, &sources.sound);
        serial(ui, &sources.serial);
        if ui
            .add(ActionButton::new("Discover", DISCOVER_HELP).disabled_because(why_not_discover(sources, starting)))
            .clicked()
        {
            asks.discover();
        }
    });
}

/// Why Discover is off, `None` while it starts the search of the local network.
fn why_not_discover(sources: &DeviceSourcesOwned, starting: bool) -> Option<&'static str> {
    if starting {
        Some("The search of the local network is starting")
    } else if sources.discover {
        None
    } else if sources.lan {
        Some("The local network is searched already, and the list follows it live")
    } else {
        Some(NO_LAN)
    }
}

/// Why the local network is not searched in a session that does not wait for Discover.
const NO_LAN: &str = off(
    "This session does not search the local network: it lists a hub of its own",
    "A browser page does not search the local network: the native app does",
);

/// The badge of the sound cards of this PC: on with the backend that lists them, else off with the reason.
fn sound(ui: &mut Ui, sound: &SoundCardsOwned) {
    let (tone, help) = match sound {
        SoundCardsOwned::Listed { backend, .. } => (
            Tone::Neutral,
            format!("Sound cards of this PC, each capture input listed as a device; opened through {}", backend.as_str()),
        ),
        SoundCardsOwned::Off { why } => (Tone::Off, format!("Sound cards are not listed: {}", why.as_str())),
        SoundCardsOwned::Denied => (Tone::Off, format!("Sound cards are not listed: {SOUND_DENIED}")),
        SoundCardsOwned::Unsearched | SoundCardsOwned::Unknown(_) => (Tone::Off, format!("Sound cards are not listed: {NO_SOUND}")),
    };
    ui.badge("sound", tone, help);
}

/// The badge of the serial ports of this PC: on while they are listed, else off with the reason (UART-4).
fn serial(ui: &mut Ui, serial: &SerialPortsOwned) {
    let (tone, help) = match serial {
        SerialPortsOwned::Listed => (
            Tone::Neutral,
            "Serial ports of this PC, each listed as a device. Listing opens none: a port opens once it is connected and used, \
             which may reset the board on it"
                .to_owned(),
        ),
        SerialPortsOwned::Off { why } => (Tone::Off, format!("Serial ports are not listed: {}", why.as_str())),
        SerialPortsOwned::Unsearched | SerialPortsOwned::Unknown(_) => (Tone::Off, format!("Serial ports are not listed: {NO_SERIAL}")),
    };
    ui.badge("serial", tone, help);
}

/// Why a session lists no serial port where it looks for none.
const NO_SERIAL: &str = off("this session does not look for them", "a browser page reaches no serial port, the native app does");

/// Why a session lists no sound card where it has no port to them.
pub(crate) const NO_SOUND: &str = "this session was opened without a port to the sound cards";

/// Why a session lists no sound card where the system keeps them from programs.
pub(crate) const SOUND_DENIED: &str = "a privacy setting of the system keeps the sound inputs from programs";

fn all(sources: &DeviceSourcesOwned) -> [Source; 5] {
    [
        Source {
            name: if sources.hub { "hub" } else { "no hub" },
            on: sources.hub,
            tone: Tone::Good,
            help: "The WireWeaver hub runs: the devices it has show, debug probes included, and a device can move into it",
            why_off: off(
                "No WireWeaver hub runs: the devices are found directly. Moving a device to the hub starts one",
                "A browser page reaches no WireWeaver hub: the native app does",
            ),
        },
        Source {
            name: "USB",
            on: sources.usb,
            tone: Tone::Neutral,
            help: "WireWeaver devices on this PC's USB ports",
            why_off: off(
                "USB is not searched: this session lists a hub of its own",
                "A browser page reaches no USB device: the native app does",
            ),
        },
        Source {
            name: "LAN",
            on: sources.lan,
            tone: Tone::Neutral,
            help: "WireWeaver devices on the local network, found by DNS-SD",
            why_off: if sources.discover {
                "The local network is not searched yet: Discover starts the search"
            } else {
                NO_LAN
            },
        },
        Source {
            name: "this app",
            on: sources.in_process,
            tone: Tone::Neutral,
            help: "Devices served inside this app, such as simulated ones",
            why_off: "Devices served inside this app are not listed",
        },
        Source {
            name: "RTT",
            on: sources.rtt,
            tone: Tone::Neutral,
            help: "Debug probes, read over RTT",
            why_off: off(NO_RTT, "A browser page reaches no debug probe: the native app does"),
        },
    ]
}
