//! The way to a contract: a light for each step, and what it reached.

use super::offer;
use egui::{Label, RichText, Ui, UiBuilder, vec2};
use portwright_api::{CcPolarity, PdState};
use sw_device_panels::DevicePanel;
use sw_portwright::pd::Pd;
use ve_device::{State, Steps};
use ve_theme::{Tip, Tokens};

/// The way to a contract.
const STEPS: [&str; 4] = ["source", "device", "VBUS", "contract"];
/// What stands for a word that is not known.
const NONE: &str = "\u{2013}";
/// The room [Steps] keeps between the names of two steps: with it around the row, each step has a quarter.
const BETWEEN: f32 = 12.0;
/// The height of the words.
const WORDS: f32 = 14.0;

/// The lights of the steps with their names, and under each what it reached.
pub(super) fn show(ui: &mut Ui, device: &DevicePanel<Pd>) {
    let (done, state) = reached(device);
    let about = "The source is on, a device is found, it gets VBUS, and both agree on a current.";
    let tokens = Tokens::of_ui(ui);
    let is_live = device.state() == State::Ready;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let row = ui.add(Steps::new("Negotiation", about, &STEPS, done).with_names().state(state)).rect;
        let (words, _) = ui.allocate_exact_size(vec2(row.width(), WORDS), egui::Sense::hover());
        let quarter = (row.width() + BETWEEN) / STEPS.len() as f32;
        let is_refused = device.model().refusal().is_some();
        let mut place = words.expand2(vec2(BETWEEN / 2.0, 0.0));
        // the outer words reach past the row: a child draws them, so that the card grows no wider
        let mut under = ui.new_child(UiBuilder::new().max_rect(place));
        for (index, (step, word)) in STEPS.into_iter().zip(words_of(device.model())).enumerate() {
            let (here, rest) = place.split_left_right_at_x(place.left() + quarter);
            place = rest;
            let ink = match index {
                _ if !is_live => tokens.colors.text_muted,
                2 if is_refused => tokens.colors.crit,
                _ if index < done => tokens.colors.text,
                _ => tokens.colors.text_muted,
            };
            let shown = under.put(here, Label::new(RichText::new(word).small().color(ink)).selectable(false));
            Tip::new(step).text(about).show(shown);
        }
    });
}

/// What each of [STEPS] reached, in a word. With the source off it looks for no device and drives no VBUS.
fn words_of(pd: &Pd) -> [String; 4] {
    let none = || NONE.to_owned();
    let device = match pd.cc() {
        Some(CcPolarity::Cc1) => "on CC1",
        Some(CcPolarity::Cc2) => "on CC2",
        Some(_) => "found",
        None => "none",
    };
    let contract = match &pd.state {
        Some(PdState::Contract { contract, .. }) => offer::amps(Some(contract.operating_current.to_f64())).to_string(),
        Some(PdState::NoPd { .. }) => "no PD".to_owned(),
        _ => none(),
    };
    match &pd.state {
        None | Some(PdState::Unknown(_)) => [none(), none(), none(), none()],
        Some(PdState::Off) => ["off".to_owned(), none(), none(), none()],
        Some(_) => ["on".to_owned(), device.to_owned(), vbus_word(pd).to_owned(), contract],
    }
}

/// Whether the source gave the device VBUS, in a word.
fn vbus_word(pd: &Pd) -> &'static str {
    match &pd.state {
        Some(PdState::Contract { .. } | PdState::NoPd { .. }) => "on",
        Some(PdState::Attached { .. }) if pd.has_vbus() => "on",
        _ if pd.refusal().is_some() => "refused",
        _ => "off",
    }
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
        Some(PdState::Attached { .. }) if pd.has_vbus() => (3, State::busy("asks")),
        Some(PdState::Attached { .. }) => (2, State::busy("waits")),
        Some(PdState::Contract { .. }) => (4, State::Ready),
        Some(PdState::NoPd { .. }) => (3, State::Ready),
        Some(PdState::Failed { .. }) => match pd.refusal() {
            Some(refusal) => (2, State::refused(refusal.reason)),
            None => (2, State::trouble("off", "VBUS stays off until the device is plugged in again.")),
        },
        Some(_) => (
            0,
            State::warning("unknown", "The firmware is newer than this app: it reports a state the app does not know."),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::{GuardTrip, PdContract, PdEventOwned, PdPort, PdRecordOwned, VbusState};
    use sw_tree::live::Model as _;
    use sw_tree::typed::Value;
    use ww_si::{Ampere, Second, Volt};

    const CC: CcPolarity = CcPolarity::Cc2;

    fn at(state: PdState) -> Pd {
        Pd { state: Some(state), ..Pd::default() }
    }

    #[test]
    fn the_words_say_what_was_reached() {
        assert_eq!(words_of(&Pd::default()), [NONE; 4]);
        assert_eq!(words_of(&at(PdState::Off)), ["off", NONE, NONE, NONE]);
        assert_eq!(words_of(&at(PdState::Unattached)), ["on", "none", "off", NONE]);
        assert_eq!(words_of(&at(PdState::Attached { cc: CC })), ["on", "on CC2", "off", NONE]);
        assert_eq!(words_of(&at(PdState::NoPd { cc: CC })), ["on", "on CC2", "on", "no PD"]);
        let contract = PdContract {
            object_position: 1,
            voltage: Volt::base(5.0_f32),
            operating_current: Ampere::milli(500_u32),
            max_current: Ampere::milli(3_000_u32),
        };
        let agreed = at(PdState::Contract { cc: CcPolarity::Cc1, contract });
        assert_eq!(words_of(&agreed), ["on", "on CC1", "on", "0.50 A"]);
    }

    #[test]
    fn a_device_without_pd_misses_only_the_contract() {
        assert_eq!(steps_of(&at(PdState::NoPd { cc: CC })), (3, State::Ready));
    }

    #[test]
    fn a_refusal_is_told_from_a_source_that_gave_up() {
        let mut pd = at(PdState::Failed { cc: CC });
        pd.vbus = Some(VbusState::Off);
        assert_eq!(words_of(&pd), ["on", "on CC2", "off", NONE]);
        pd.vbus = Some(VbusState::Tripped(GuardTrip::OverVoltage));
        assert_eq!(words_of(&pd), ["on", "on CC2", "refused", NONE]);
        assert_eq!(steps_of(&pd), (2, State::refused("VBUS went above the voltage limit.")));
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
