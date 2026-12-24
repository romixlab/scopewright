//! What the start card says and offers (PLAT-6): with a device connected it names the device and leads to recording it
//! and to its API, and in a board's own page it offers that board alone.

use crate::hints::{ACTIONS, CONNECT, OPEN_DEVICE, RECORD_INPUT, TEXT};
use egui::{Context, Id};

/// A connected device, as the start card names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartDevice {
    /// Its role in the session: what commands and tracks name it by.
    pub role: String,
    /// What it is, as it tells.
    pub product: String,
}

impl StartDevice {
    /// "pw0 (portwright)", the product left out where it says nothing more.
    fn name(&self) -> String {
        if self.product.is_empty() || self.product == self.role {
            self.role.clone()
        } else {
            format!("{} ({})", self.role, self.product)
        }
    }
}

fn devices_id() -> Id {
    Id::new("sw_timeline_ui::start_devices")
}

fn only_page_id() -> Id {
    Id::new("sw_timeline_ui::only_page_device")
}

/// Tells the start cards of `ctx` which devices are connected.
pub fn give_start_devices(ctx: &Context, devices: Vec<StartDevice>) {
    let before = ctx.data_mut(|data| {
        let before = data.get_temp::<Vec<StartDevice>>(devices_id()).unwrap_or_default();
        data.insert_temp(devices_id(), devices.clone());
        before
    });
    if before != devices {
        ctx.request_repaint();
    }
}

/// Tells the start cards of `ctx` that the app runs in a board's own page: every board accepts its own page alone, so no
/// other can be connected from here.
pub fn keep_to_page_device(ctx: &Context) {
    ctx.data_mut(|data| data.insert_temp(only_page_id(), true));
}

/// One way to start: a button of the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Way {
    pub(crate) id: &'static str,
    pub(crate) label: String,
    pub(crate) help: String,
}

impl Way {
    fn new(id: &'static str, label: impl Into<String>, help: impl Into<String>) -> Self {
        Self { id, label: label.into(), help: help.into() }
    }
}

/// The card's text and buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ways {
    pub(crate) text: String,
    pub(crate) all: Vec<Way>,
}

impl Ways {
    /// What the start cards of `ctx` say now.
    pub(crate) fn of(ctx: &Context) -> Self {
        let (devices, only_page) = ctx.data(|data| {
            let devices = data.get_temp::<Vec<StartDevice>>(devices_id()).unwrap_or_default();
            (devices, data.get_temp::<bool>(only_page_id()).unwrap_or_default())
        });
        Self::with(&devices, only_page)
    }

    /// What they say with `devices` connected, in a page that reaches its own board alone when `only_page`.
    fn with(devices: &[StartDevice], only_page: bool) -> Self {
        let instead = match devices {
            [] if only_page => vec![Way::new(
                CONNECT,
                "Connect this board",
                "Shows the Devices page: why this page's board is not connected, and the button that connects it",
            )],
            [] => Vec::new(),
            [device] => vec![
                record(&format!("Record from {}", device.role)),
                Way::new(
                    OPEN_DEVICE,
                    format!("Open {}", device.role),
                    format!("Shows the API view of {}: call any method, read any property, watch any stream", device.role),
                ),
            ],
            _ => vec![
                record("Record from a device"),
                Way::new(CONNECT, "Show the devices", "Shows the Devices page: the connected devices, each with its views"),
            ],
        };
        let mut all = Vec::with_capacity(ACTIONS.len() + 1);
        for (id, label, help) in ACTIONS {
            if id == CONNECT && !instead.is_empty() {
                all.extend(instead.iter().cloned());
            } else {
                all.push(Way::new(id, label, help));
            }
        }
        Self { text: text(devices, only_page), all }
    }
}

fn record(label: &str) -> Way {
    Way::new(
        RECORD_INPUT,
        label,
        "Opens the list of what can be recorded: tick streams and properties there. Nothing records before Record is pressed",
    )
}

/// The card's text for `devices`.
fn text(devices: &[StartDevice], only_page: bool) -> String {
    let rest = "Or open a project, import a file, or drop one here: its track starts where you drop it.";
    if devices.is_empty() {
        return if only_page {
            format!("This page's board is not connected, and a board's own page reaches no other one. {rest}")
        } else {
            TEXT.to_owned()
        };
    }
    let names: Vec<_> = devices.iter().map(StartDevice::name).collect();
    let (are, their) = if devices.len() == 1 { ("is", "its") } else { ("are", "their") };
    let alone = if only_page { " This page reaches this board alone." } else { "" };
    format!(
        "{} {are} connected. Tick {their} sources and press Record: {their} streams show here while they are recorded, and so \
         does each act on hardware. {rest}{alone}",
        names.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(role: &str) -> StartDevice {
        StartDevice { role: role.to_owned(), product: "portwright".to_owned() }
    }

    fn labels(ways: &Ways) -> Vec<&str> {
        ways.all.iter().map(|way| way.label.as_str()).collect()
    }

    #[test]
    fn a_connected_device_is_named_and_no_connecting_is_offered() {
        let ways = Ways::with(&[device("pw0")], false);
        assert_eq!(labels(&ways), ["Record from pw0", "Open pw0", "Open a project", "Import a file", "Try the demo"]);
        assert!(ways.text.starts_with("pw0 (portwright) is connected."), "{}", ways.text);
    }

    #[test]
    fn several_connected_devices_lead_to_their_list() {
        let ways = Ways::with(&[device("pw0"), device("pw1")], false);
        assert_eq!(labels(&ways).get(..2), Some(["Record from a device", "Show the devices"].as_slice()));
        assert!(ways.text.starts_with("pw0 (portwright), pw1 (portwright) are connected."), "{}", ways.text);
    }

    #[test]
    fn a_boards_own_page_offers_its_board_alone() {
        let ways = Ways::with(&[], true);
        assert_eq!(labels(&ways).first(), Some(&"Connect this board"));
        assert!(!ways.text.contains("Connect a device"), "{}", ways.text);
        assert!(Ways::with(&[device("pw0")], true).text.ends_with("This page reaches this board alone."));
    }

    #[test]
    fn without_a_device_it_says_how_to_connect_one() {
        let ways = Ways::with(&[], false);
        assert_eq!(labels(&ways).first(), Some(&"Connect a device"));
        assert_eq!(ways.text, TEXT);
    }
}
