//! The Pins panel: the board and the plug with what each pin carries, who holds the pins, and the signal level (PWR-3).
//!
//! `picture` draws the board and the plug, `sbu` the side channel and the header, `level` VIO.

mod level;
mod picture;
mod sbu;

use egui::Ui;
use portwright_api::{DataPath, Orientation, TargetLevel, VioError};
use sw_panels::{DevicePanel, DeviceView, Failed};
use sw_portwright::pins::{Pins, found};
use sw_portwright::words;
use ve_device::{Number, State};
use ww_si::Volt;

sw_panels::role_panel! {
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
        let card = device.card("Pins").not_here("H0 at VIO", "H0 works at 3.3 V only.");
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
            Ask::Data(data) => device.send(DATA, move |device| async move {
                device.set("plug.data", &data).await.map_err(|why| words::told::<VioError>(why.into()))?;
                Ok::<_, Failed>(match data {
                    DataPath::Connected => "USB data is connected.".to_owned(),
                    DataPath::Cut => "USB data is cut.".to_owned(),
                })
            }),
            Ask::Orientation(orientation) => device.send(ORIENTATION, move |device| async move {
                device.set("plug.orientation", &orientation).await?;
                Ok("The next session on the SBU pins uses that side.".to_owned())
            }),
            Ask::Release => device.send(RELEASE, |device| async move {
                device.call::<_, ()>("sbu.release", &()).await?;
                Ok("The SBU pins are free.".to_owned())
            }),
            Ask::RouteUsb => device.send(ROUTE_USB, |device| async move {
                device
                    .call::<_, ()>("sbu.route_usb", &true)
                    .await
                    .map_err(|why| words::told::<VioError>(why.into()))?;
                Ok::<_, Failed>("The SBU pins carry USB.".to_owned())
            }),
            Ask::Pullups(on) => device.send(PULLUPS, move |device| async move {
                device.set("sbu.pullups", &on).await.map_err(|why| words::told::<VioError>(why.into()))?;
                Ok::<_, Failed>(if on {
                    "The pull-ups are on.".to_owned()
                } else {
                    "The pull-ups are off.".to_owned()
                })
            }),
            Ask::ReleaseIo => device.send(RELEASE_IO, |device| async move {
                device.call::<_, ()>("header.release_io", &()).await?;
                Ok("The header UART has H1 and H2 again.".to_owned())
            }),
            Ask::Vio(level) => device.send(VIO, move |device| async move {
                device.write::<_, VioError>("vio.level", &level).await.map_err(words::told)?;
                let volts = level.to_f64();
                let is_on = volts > 0.0;
                Ok::<_, Failed>(if is_on {
                    format!("VIO goes to {}.", written(Some(volts)))
                } else {
                    "VIO goes off.".to_owned()
                })
            }),
            Ask::Detect => device.send(DETECT, |device| async move {
                let target = device.ask::<_, TargetLevel, VioError>("vio.detect", &()).await.map_err(words::told)?;
                Ok::<_, Failed>(found(&target))
            }),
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
fn sbu_said(pins: &Pins, missing: Option<&str>, free: &str) -> String {
    match (pins.sbu, pins.sbu_holder()) {
        (None, _) => missing.unwrap_or("Not read from the device yet.").to_owned(),
        (Some(_), Some(holder)) => format!("{}.", words::held(&holder)),
        (Some(_), None) => free.to_owned(),
    }
}

/// The state of the control that sends `request`: disabled with the reason `hold` while the dongle answers and there is
/// one.
fn control(device: &DevicePanel<Pins>, request: &str, hold: Option<String>) -> State {
    held_back(device.state_of(request), hold)
}

/// `state`, or disabled with the reason `hold` where the control could be used otherwise.
fn held_back(state: State, hold: Option<String>) -> State {
    match (state, hold) {
        (State::Ready | State::Trouble { .. }, Some(why)) => State::not_now(why),
        (state, _) => state,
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
