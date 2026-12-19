//! Where the devices are looked for (DEV-8): the hub, while it runs, and the sources this app reads itself; Discover
//! starts the search of the local network where it waits for it (DEV-18).

use crate::Asks;
use egui::Ui;
use sw_api::sw_devices_api::DeviceSources;
use ve_theme::{ActionButton, Tone, UiExt as _};

/// Why debug probes are not searched by this app (DEV-16).
pub(crate) const NO_RTT: &str = "RTT devices show only through a running hub: this app does not search debug probes itself";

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
pub(crate) fn line(ui: &mut Ui, sources: &DeviceSources, starting: bool, asks: &mut Asks) {
    ui.horizontal_wrapped(|ui| {
        ui.muted_label("Looked for on")
            .on_hover_text("Where this app looks for devices; the list follows each of them live");
        for source in all(sources) {
            let (tone, help) = if source.on {
                (source.tone, source.help)
            } else {
                (Tone::Off, source.why_off)
            };
            ui.badge(source.name, tone, help);
        }
        if ui
            .add(ActionButton::new("Discover", DISCOVER_HELP).disabled_because(why_not_discover(sources, starting)))
            .clicked()
        {
            asks.discover();
        }
    });
}

/// Why Discover is off, `None` while it starts the search of the local network.
fn why_not_discover(sources: &DeviceSources, starting: bool) -> Option<&'static str> {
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
const NO_LAN: &str = "This session does not search the local network: it lists a hub of its own";

fn all(sources: &DeviceSources) -> [Source; 5] {
    [
        Source {
            name: if sources.hub { "hub" } else { "no hub" },
            on: sources.hub,
            tone: Tone::Good,
            help: "The WireWeaver hub runs: the devices it has show, debug probes included, and a device can move into it",
            why_off: "No WireWeaver hub runs: the devices are found directly. Moving a device to the hub starts one",
        },
        Source {
            name: "USB",
            on: sources.usb,
            tone: Tone::Neutral,
            help: "WireWeaver devices on this PC's USB ports",
            why_off: "USB is not searched: this session lists a hub of its own",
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
            why_off: NO_RTT,
        },
    ]
}
