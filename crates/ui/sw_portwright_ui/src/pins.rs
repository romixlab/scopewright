//! The Pins panel: the board and the plug with what each pin carries, who holds the pins, and the signal level (PWR-3).
//!
//! `picture` draws the board and the plug, `copper` the board's VBUS and USB, `sbu` the side channel and the header, `level` VIO; `requests` sends what the
//! person asks for.

mod copper;
mod level;
mod picture;
mod requests;
mod sbu;

use egui::Ui;
use portwright_api::{DataPath, Orientation};
use sw_device_panels::{DevicePanel, DeviceView};
use sw_portwright::pins::Pins;
use sw_portwright::send::NotSendable;
use sw_portwright::words;
use ve_device::{Number, State};
use ww_si::Volt;

sw_device_panels::role_panel! {
    kind: "portwright-pins",
    title: "Pins",
    about: "The board with what each pin carries: data path, orientation, SBU owner, header, I/O voltage.",
    traits: [("portwright_api", "Sbu"), ("portwright_api", "Vio")],
    view: PinsView,
}

/// The requests of the panel, by the names their controls ask after.
const DATA: &str = "plug.data";
const ORIENTATION: &str = "plug.orientation";
const RELEASE: &str = "sbu.release";
const ROUTE_USB: &str = "sbu.route_usb";
const PULLUPS: &str = "sbu.pullups";
const RELEASE_IO: &str = "header.release_io";
const VIO: &str = "vio.level";
const DETECT: &str = "vio.detect";

/// Why a Main board offers no USB on the SBU pins.
const NO_SBU_USB: &str = "Only the Plus board has a port of its hub wired to the SBU pins.";

/// What the person asked for.
#[derive(Debug, Clone, PartialEq)]
enum Ask {
    /// The USB data lines of the plug connected or cut.
    Data(DataPath),
    /// This side of the plug as the first.
    Orientation(Orientation),
    /// The SBU lines let go.
    Release,
    /// The SBU lines on the hub, as USB.
    RouteUsb,
    /// The pull-ups of the SBU lines on or off.
    Pullups(bool),
    /// H1 and H2 back to the header UART.
    ReleaseIo,
    /// This signal level; 0 switches it off.
    Vio(Volt),
    /// The target's level measured and taken.
    Detect,
    /// A value for this request that the dongle cannot read: nothing is sent.
    Refused(&'static str, NotSendable),
}

/// The Pins panel; nothing is typed in it, so it keeps nothing.
#[derive(Default)]
struct PinsView;

impl DeviceView for PinsView {
    type Model = Pins;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Pins>) -> Vec<Ask> {
        let mut asks = Vec::new();
        let holder = device.model().sbu_holder().filter(|_| device.state() == State::Ready);
        let foot = holder.map(|holder| format!("SBU pins: {}. The others wait for it.", words::held(&holder)));
        let card = device.card(ui).not_here("H0 at VIO", "H0 works at 3.3 V only.");
        let card = if device.model().lacks_sbu_usb() {
            card.not_here("SBU as USB", NO_SBU_USB)
        } else {
            card
        };
        let card = match &foot {
            Some(foot) => card.note(foot),
            None => card,
        };
        card.show(ui, |ui| {
            picture::board(ui, device);
            picture::plug(ui, device, &mut asks);
            sbu::lines(ui, device, &mut asks);
            level::vio(ui, device, &mut asks);
            sbu::header(ui, device, &mut asks);
        });
        asks
    }

    fn send(device: &mut DevicePanel<Pins>, ask: Ask) {
        match ask {
            Ask::Data(path) => requests::data(device, path),
            Ask::Orientation(side) => requests::orientation(device, side),
            Ask::Release => requests::let_go(device, RELEASE, "The SBU pins are free."),
            Ask::RouteUsb => requests::route_usb(device),
            Ask::Pullups(on) => requests::pullups(device, on),
            Ask::ReleaseIo => requests::let_go(device, RELEASE_IO, "The header UART has H1 and H2 again."),
            Ask::Vio(level) => requests::vio(device, level),
            Ask::Detect => requests::detect(device),
            Ask::Refused(request, why) => device.refuse(request, &why),
        }
    }

    fn stats(pins: &Pins) -> Vec<(String, String)> {
        let holder = pins.sbu_holder().map_or_else(|| "free".to_owned(), |holder| words::held(&holder));
        let sbu = pins.sbu.map_or_else(|| "–".to_owned(), |_| holder);
        vec![
            ("SBU".to_owned(), sbu),
            ("VIO".to_owned(), written(pins.vio.as_ref().map(|level| level.to_f64())).to_string()),
        ]
    }
}

/// A signal level as the panel writes it.
fn written(volts: Option<f64>) -> Number {
    Number::volts(volts)
}

/// What has the SBU pins, as a sentence: `free` while nothing does, `missing` or that it is not read before the dongle
/// said it.
pub(crate) fn sbu_said(pins: &Pins, missing: Option<&str>, free: &str) -> String {
    match (pins.sbu, pins.sbu_holder()) {
        (None, _) => missing.unwrap_or("Not read from the device yet.").to_owned(),
        (Some(_), Some(holder)) => format!("{}.", words::held(&holder)),
        (Some(_), None) => free.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::SbuFunction;

    #[test]
    fn the_sbu_pins_are_not_free_before_the_dongle_said_so() {
        let mut pins = Pins::default();
        assert_eq!(sbu_said(&pins, None, "Free."), "Not read from the device yet.");
        assert_eq!(sbu_said(&pins, Some("The firmware lacks it"), "Free."), "The firmware lacks it");
        pins.sbu = Some(SbuFunction::Off);
        assert_eq!(sbu_said(&pins, None, "Free."), "Free.");
        pins.sbu = Some(SbuFunction::Swd);
        assert_eq!(sbu_said(&pins, None, "Free."), "In use by an SWD session.");
    }
}
