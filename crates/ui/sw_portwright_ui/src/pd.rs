//! The USB PD panel: how far the source got with the device, what it offers, and the messages of both (PWR-4).
//!
//! While the source is off, the offer is a pick of the panel that Start sends. While it runs, a new pick is sent at once.

mod messages;
mod offer;

use egui::{Align, Layout, Ui};
use offer::Offer;
use portwright_api::{PdSource, PdSourceError, PdState};
use sw_panels::{DevicePanel, DeviceView, Failed};
use sw_portwright::pd::Pd;
use sw_portwright::send::NotSendable;
use sw_portwright::words;
use ve_device::{PanelButton, State, Steps, block};

sw_panels::role_panel! {
    kind: "portwright-pd",
    title: "USB PD",
    about: "What the plug offers as a source, and the contract with the device.",
    traits: [("portwright_api", "PlugPd")],
    view: PdView,
}

/// The request of the panel, by the name its controls ask after.
const SOURCE: &str = "plug.pd.source";

/// The way to a contract.
const STEPS: [&str; 4] = ["source", "device", "VBUS", "contract"];
/// The width of Start and Stop, so the button stays in place.
const BUTTON: f32 = 62.0;

/// The USB PD panel.
#[derive(Default)]
struct PdView {
    /// What Start offers: the pick while the source is off, else what it runs with.
    offer: Offer,
}

impl DeviceView for PdView {
    type Model = Pd;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Pd>) -> Vec<Ask> {
        let running = device.model().source.as_ref().and_then(Offer::of);
        let is_running = running.is_some();
        if let Some(running) = running {
            self.offer = running;
        }
        let mut asks = Vec::new();
        let foot = foot(device.model()).filter(|_| device.state() == State::Ready);
        let why = "The dongle passes the computer's 5 V on. It cannot make other voltages.";
        let card = device.card(ui).not_here("9 to 20 V", why);
        let card = match &foot {
            Some(Foot::Note(text)) => card.note(text),
            Some(Foot::Look(matter, then)) => card.warning(matter, then),
            Some(Foot::Trouble(matter, then)) => card.trouble(matter, then),
            None => card,
        };
        card.show(ui, |ui| {
            asks.extend(block(ui, |ui| progress(ui, device, (&self.offer, is_running))));
            match offer::section(ui, device, &self.offer) {
                Some(Ok(wanted)) if is_running => asks.push(asked(wanted.source())),
                Some(Ok(wanted)) => self.offer = wanted,
                Some(Err(why)) => asks.push(Ask::Refused(why)),
                None => {}
            }
            messages::section(ui, device);
        });
        asks
    }

    fn send(device: &mut DevicePanel<Pd>, ask: Ask) {
        let source = match ask {
            Ask::Source(source) => source,
            Ask::Refused(why) => return device.refuse(SOURCE, &why),
        };
        let is_running = device.model().source.as_ref().and_then(Offer::of).is_some();
        device.send(SOURCE, move |device| async move {
            device.write::<_, PdSourceError>(SOURCE, &source).await.map_err(words::told)?;
            let done = match source {
                PdSource::Off => "The source is stopped.",
                _ if is_running => "The source starts over with the new offer.",
                _ => "The source is started.",
            };
            Ok::<_, Failed>(done.to_owned())
        });
    }

    fn stats(pd: &Pd) -> Vec<(String, String)> {
        let taken = pd.contract().map(|contract| contract.operating_current.to_f64());
        vec![("contract".to_owned(), offer::amps(taken).to_string())]
    }
}

/// What the person asked for.
#[derive(Debug, Clone, PartialEq)]
enum Ask {
    /// The source to do this.
    Source(PdSource),
    /// An offer the dongle cannot read: nothing is sent.
    Refused(NotSendable),
}

/// The request for `source`; its refusal when it cannot be sent.
fn asked(source: Result<PdSource, NotSendable>) -> Ask {
    source.map_or_else(Ask::Refused, Ask::Source)
}

/// What the foot of the card says: the matter, and what follows from it.
#[derive(Debug, PartialEq)]
enum Foot {
    /// Plain news.
    Note(String),
    /// It works, but needs a look.
    Look(&'static str, String),
    /// It does not work.
    Trouble(&'static str, &'static str),
}

/// What there is to say of the contract.
fn foot(pd: &Pd) -> Option<Foot> {
    if let Some(contract) = pd.contract() {
        let (taken, could_use) = (contract.operating_current, contract.max_current);
        let then = format!("{} of {}.", offer::amps(Some(taken.to_f64())).digits(), offer::amps(Some(could_use.to_f64())));
        return (could_use > taken).then_some(Foot::Look("Takes less than it could use:", then));
    }
    match pd.state.as_ref()? {
        PdState::NoPd { .. } => {
            let allowed = pd.source.as_ref().and_then(Offer::of)?.allowed_without_pd();
            Some(Foot::Note(format!("No PD: it may draw what CC allows, {allowed}.")))
        }
        PdState::Failed { .. } => Some(Foot::Trouble("Failed: VBUS is off.", "Unplug the device and plug it in again.")),
        _ => None,
    }
}

/// How far the source got with the device, and the button that starts and stops it.
fn progress(ui: &mut Ui, device: &DevicePanel<Pd>, (offer, is_running): (&Offer, bool)) -> Option<Ask> {
    let (done, state) = reached(device);
    let about = "The source is on, a device is found, it gets VBUS, and both agree on a current.";
    ui.horizontal(|ui| {
        ui.add(Steps::new("Negotiation", about, &STEPS, done).with_names().state(state));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (label, about, wanted) = if is_running {
                ("Stop", "Plug VBUS goes back to its own switch.", Ok(PdSource::Off))
            } else {
                let about = "The dongle offers power like a charger. From then on it alone switches plug VBUS.";
                ("Start", about, offer.source())
            };
            let button = PanelButton::new(label, about).width(BUTTON).state(control(device));
            ui.add(button).clicked().then(|| asked(wanted))
        })
        .inner
    })
    .inner
}

/// How many of [STEPS] are done, and how the next one stands; all grey while the device's values are old.
fn reached(device: &DevicePanel<Pd>) -> (usize, State) {
    let (done, state) = steps_of(device.model());
    match device.missing("plug.pd.state") {
        Some(why) => (done, State::not_now(why)),
        None if device.state() == State::Ready => (done, state),
        None => (done, device.state()),
    }
}

/// How many of [STEPS] `pd` says are done, and how the next one stands. VBUS is done once the source logged it.
fn steps_of(pd: &Pd) -> (usize, State) {
    match &pd.state {
        None | Some(PdState::Off) => (0, State::Ready),
        Some(PdState::Unattached) => (1, State::busy("waits")),
        Some(PdState::Attached { .. }) if pd.log.has_vbus() => (3, State::busy("asks")),
        Some(PdState::Attached { .. }) => (2, State::busy("waits")),
        Some(PdState::Contract { .. }) => (4, State::Ready),
        Some(PdState::NoPd { .. }) => (3, State::Ready),
        Some(PdState::Failed { .. }) => (2, State::trouble("off", "VBUS stays off until the device is plugged in again.")),
        Some(_) => (
            0,
            State::warning("unknown", "The firmware is newer than this app: it reports a state the app does not know."),
        ),
    }
}

/// The state of the controls of the source: disabled with the reason on a firmware without it.
fn control(device: &DevicePanel<Pd>) -> State {
    once_read(device.model(), device.known(SOURCE))
}

/// `state`, but unread until the device said what its source does: Start would cut a contract nobody saw.
fn once_read(pd: &Pd, state: State) -> State {
    match state {
        State::Ready if pd.source.is_none() => State::unread("Not read from the device yet."),
        state => state,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::{CcPolarity, PdEventOwned, PdPort, PdRecordOwned};
    use sw_tree::live::Model as _;
    use sw_tree::typed::Value;
    use ww_si::{Ampere, Second};

    const CC: CcPolarity = CcPolarity::Cc2;

    #[test]
    fn a_device_without_pd_is_told_what_it_may_draw() {
        let offer = |max_current| PdSource::Source { max_current, sender_response: None };
        let pd = |max_current| Pd {
            source: Some(offer(max_current)),
            state: Some(PdState::NoPd { cc: CC }),
            ..Pd::default()
        };
        let note = |allowed: &str| Some(Foot::Note(format!("No PD: it may draw what CC allows, {allowed}.")));
        assert_eq!(foot(&pd(Ampere::milli(1_490_u32))), note("0.9 A"));
        assert_eq!(foot(&pd(Ampere::milli(1_500_u32))), note("1.5 A"));
        assert_eq!(foot(&pd(Ampere::milli(3_000_u32))), note("3 A"));
        assert_eq!(steps_of(&pd(Ampere::milli(500_u32))), (3, State::Ready));
    }

    #[test]
    fn nothing_can_be_started_before_the_source_is_read() {
        let unread = Pd::default();
        assert!(!once_read(&unread, State::Ready).takes_input());
        let off = Pd { source: Some(PdSource::Off), ..Pd::default() };
        assert_eq!(once_read(&off, State::Ready), State::Ready);
    }

    #[test]
    fn vbus_is_done_only_when_the_dongle_logged_it() {
        let mut pd = Pd { state: Some(PdState::Attached { cc: CC }), ..Pd::default() };
        assert_eq!(steps_of(&pd).0, 2);
        let on = PdRecordOwned {
            time: Second::milli(5_u32),
            port: PdPort::Plug,
            event: PdEventOwned::Vbus { on: true },
        };
        pd.take(&Value::of("pd_log", None, &on).expect("a record")).expect("a record");
        assert_eq!(steps_of(&pd).0, 3);
    }
}
