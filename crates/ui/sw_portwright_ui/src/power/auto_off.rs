//! The row of the time after which the plug goes off by itself: the countdown, its renewal, and the menu of times.
//!
//! Both controls write `plug.vbus_off_after` alone. A write of the mode would set the limits of the switch anew.

use super::Ask;
use core::time::Duration;
use egui::{Button, Popup, Ui};
use portwright_api::{PowerError, VbusState};
use sw_device_panels::DevicePanel;
use sw_panels::Failed;
use sw_portwright::power::{Countdown, Power, clock_text, duration, next_change};
use sw_portwright::words;
use ve_device::{Number, PanelButton, State, Value, row_with};
use ve_theme::Tip;
use ww_si::Millis;

/// The property, and the request that writes it.
const OFF_AFTER: &str = "plug.vbus_off_after";

const NAME: &str = "Auto-off";
const ABOUT: &str = "When the dongle switches plug VBUS off by itself. The dongle counts, also while the app is closed or the plug \
     was cut. Switching the plug off ends the time.";

/// The widths of the row's parts. The value has room for the longest one, so the buttons never move.
const NAME_WIDTH: f32 = 56.0;
const VALUE_WIDTH: f32 = 100.0;
const RENEW_WIDTH: f32 = 64.0;
const MENU_WIDTH: f32 = 76.0;

/// The times of the menu. The dongle takes one second to 24 hours.
const TIMES: [(&str, Millis<u32>); 7] = [
    ("1 min", Millis::new(60_000)),
    ("5 min", Millis::new(300_000)),
    ("15 min", Millis::new(900_000)),
    ("30 min", Millis::new(1_800_000)),
    ("1 h", Millis::new(3_600_000)),
    ("4 h", Millis::new(14_400_000)),
    ("24 h", Millis::new(86_400_000)),
];

/// The countdown as the row last showed it.
#[derive(Debug, Default)]
pub(super) struct AutoOff {
    countdown: Countdown,
    /// The time left. It stands still while the dongle is away.
    left: Option<Duration>,
}

impl AutoOff {
    /// Draws the row; gives back what was asked for.
    pub(super) fn show(&mut self, ui: &mut Ui, device: &DevicePanel<Power>) -> Option<Ask> {
        self.count(ui, device);
        let power = device.model();
        let state = control_state(device);
        row_with(ui, NAME, NAME_WIDTH, |ui| {
            let value = Value::new(NAME, ABOUT, Number::text(said(power, self.left), ""));
            ui.add(value.digits_width(VALUE_WIDTH).state(value_state(device)));
            let renewed = renew(ui, power.off_after.set(), &state);
            renewed.or_else(|| menu(ui, power.off_after.set(), state))
        })
    }

    /// Counts down to now, and draws again when the clock shows the next second.
    fn count(&mut self, ui: &Ui, device: &DevicePanel<Power>) {
        if device.state() != State::Ready {
            return;
        }
        let now = Duration::try_from_secs_f64(sw_across::time(ui.ctx())).unwrap_or_default();
        self.left = self.countdown.left(&device.model().off_after, now);
        if let Some(next) = self.left.and_then(next_change) {
            ui.ctx().request_repaint_after(next);
        }
    }
}

/// The row's value in words, with `left` of the countdown; `None` before the dongle said it.
fn said(power: &Power, left: Option<Duration>) -> Option<String> {
    if !power.off_after.is_read() {
        return None;
    }
    Some(match left {
        Some(left) => format!("in {}", clock_text(left)),
        None if power.vbus == Some(VbusState::TimeUp) => "time ran out".to_owned(),
        None => "never".to_owned(),
    })
}

/// Why the row does nothing on a firmware without the property; `None` where it is there.
fn lacks(device: &DevicePanel<Power>) -> Option<State> {
    let why = device.missing(OFF_AFTER)?;
    Some(State::not_now(format!("Needs a newer firmware of the dongle: {why}.")))
}

/// The state of the value.
fn value_state(device: &DevicePanel<Power>) -> State {
    lacks(device).unwrap_or_else(|| match device.state() {
        State::Ready if !device.model().off_after.is_read() => super::unread(),
        state => state,
    })
}

/// The state of both controls: they need the plug on, as a time set before would count down on a plug that is off.
fn control_state(device: &DevicePanel<Power>) -> State {
    let power = device.model();
    lacks(device).unwrap_or_else(|| match device.state_of(OFF_AFTER) {
        state if !state.takes_input() => state,
        _ if !power.off_after.is_read() || power.vbus.is_none() => super::unread(),
        _ if !power.is_on() => State::not_now("Plug VBUS is off. Switch it on, then set how long it stays on."),
        state => state,
    })
}

/// The button that sets the time `set` again.
fn renew(ui: &mut Ui, set: Option<Millis<u32>>, state: &State) -> Option<Ask> {
    let about = set.map_or_else(String::new, |set| {
        format!(
            "Starts the time again from {}. The switch and its limits stay as they are.",
            clock_text(duration(set))
        )
    });
    let state = match set {
        None if state.takes_input() => State::not_now("No time is set. Choose one with \"Set time\"."),
        _ => state.clone(),
    };
    let button = ui.add(PanelButton::new("Renew", &about).width(RENEW_WIDTH).state(state));
    set.filter(|_| button.clicked()).map(|set| Ask::OffAfter(Some(set)))
}

/// The button with the menu of times, with `set` marked as the one that runs.
fn menu(ui: &mut Ui, set: Option<Millis<u32>>, state: State) -> Option<Ask> {
    let is_usable = state.takes_input();
    let about = "Opens the times after which the dongle switches the plug off by itself, and never.";
    let button = ui.add(PanelButton::new("Set time", about).width(MENU_WIDTH).state(state));
    // a menu that was open when the plug went off goes with it
    if !is_usable {
        return None;
    }
    let mut asked = None;
    Popup::menu(&button).show(|ui| {
        for (name, time) in TIMES {
            let entry = ui.add(Button::new(name).selected(set == Some(time)));
            let about = "The dongle switches plug VBUS off after this time, counted from now.";
            if Tip::new(name).text(about).show(entry).clicked() {
                asked = Some(Ask::OffAfter(Some(time)));
            }
        }
        let entry = ui.add(Button::new("never").selected(set.is_none()));
        let about = "Ends the time: plug VBUS stays on until it is switched off.";
        if Tip::new("never").text(about).show(entry).clicked() {
            asked = Some(Ask::OffAfter(None));
        }
    });
    asked
}

/// Sets the time after which the plug goes off, or ends it with `None`.
pub(super) fn send(device: &mut DevicePanel<Power>, after: Option<Millis<u32>>) {
    device.send(OFF_AFTER, move |device| async move {
        device.write::<_, PowerError>(OFF_AFTER, &after).await.map_err(words::told)?;
        Ok::<_, Failed>(match after {
            Some(after) => format!("Plug VBUS goes off {} from now.", clock_text(duration(after))),
            None => "Plug VBUS stays on until it is switched off.".to_owned(),
        })
    });
}
