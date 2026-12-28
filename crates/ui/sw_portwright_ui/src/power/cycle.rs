//! The power cycle and the short pulse: what they cut, for how long, and what the dongle says of it.

use super::{Ask, HELD};
use egui::{RichText, Ui};
use exact_units::units::Second as SecondUnit;
use exact_units::{Prefix, Unit as _};
use portwright_api::{PowerError, VbusPulse, VbusState};
use sw_device_panels::DevicePanel;
use sw_panels::Failed;
use sw_portwright::power::{Power, state_text};
use sw_portwright::{send, words};
use ve_device::{Dip, Kind, Number, PanelButton, Section, State, Tick, sign};
use ve_theme::Tokens;
use ww_si::{Micros, Millis, Second};

/// The requests, by the names their buttons ask after.
pub(super) const CYCLE: &str = "plug.vbus_cycle";
pub(super) const PULSE: &str = "plug.vbus_pulse";

/// The shortest cut of VBUS by a cycle: the dongle measures VBUS before it switches on again.
const VBUS_CUT_MIN: Millis<u32> = Millis::new(28);

/// The width of a button, and the least of a dip, which has the rest of its row.
const BUTTON: f32 = 104.0;
const DIP: f32 = 314.0;
/// The room [Dip] keeps before it for the names of its lines.
const DIP_NAMES: f32 = 62.0;
/// From this time on, a measured one is written in milliseconds.
const IN_MILLIS_FROM: Millis<u32> = Millis::new(1);
/// The times a dip is marked at, in seconds.
const CYCLE_TICKS: [(f64, &str); 5] = [(0.01, "10 ms"), (0.1, "100 ms"), (1.0, "1 s"), (10.0, "10 s"), (60.0, "60 s")];
const PULSE_TICKS: [(f64, &str); 6] = [
    (1e-5, "10 µs"),
    (1e-4, "100 µs"),
    (1e-3, "1 ms"),
    (1e-2, "10 ms"),
    (0.1, "100 ms"),
    (1.0, "1 s"),
];
/// The shortest and the longest off time and pulse the panel offers.
const CYCLE_TIMES: (Millis<u32>, Millis<u32>) = (Millis::new(10), Millis::new(60_000));
const PULSE_TIMES: (Micros<u32>, Micros<u32>) = (Micros::new(10), Micros::new(1_000_000));

/// The lines a power cycle cuts: VBUS or the data lines, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Cuts {
    /// The power of the plug.
    pub(super) vbus: bool,
    /// D+ and D−.
    data: bool,
    /// The sideband pins.
    sbu: bool,
}

impl Default for Cuts {
    fn default() -> Self {
        Self { vbus: true, data: false, sbu: false }
    }
}

impl Cuts {
    /// What is cut in fact: the dongle lets SBU go with every cut of VBUS and data together, and never without VBUS.
    fn has_sbu(self) -> bool {
        self.vbus && (self.sbu || self.data)
    }

    /// With VBUS cut or not; one of VBUS and the data lines always is.
    fn with_vbus(self, vbus: bool) -> Self {
        Self { vbus, data: self.data || !vbus, sbu: self.sbu && vbus }
    }

    /// As [Self::with_vbus], for the data lines.
    fn with_data(self, data: bool) -> Self {
        Self { vbus: self.vbus || !data, data, ..self }
    }
}

/// Draws the power cycle, with `cycling` while one runs; gives back what was asked for.
pub(super) fn cycle(
    ui: &mut Ui,
    device: &DevicePanel<Power>,
    cycling: Option<&State>,
    (cuts, off): (&mut Cuts, &mut Millis<u32>),
) -> Option<Ask> {
    let secs = Second::from(*off).to_f64();
    let label = format!("Cut {}", Number::secs(Some(secs)));
    let about = "Cuts the lines marked below for this long. The dongle times it, not the computer.";
    let state = cycling.cloned().unwrap_or_else(|| action_state(device, CYCLE, cuts.vbus));
    let button = PanelButton::new(&label, about).width(BUTTON).state(state);
    let (shortest, longest) = CYCLE_TIMES;
    let scale = Second::from(shortest).to_f64()..=Second::from(longest).to_f64();
    let about = "Up to 60 s, on a logarithmic scale. VBUS is cut for at least about 28 ms. Drag the end of the dip.";
    let rows = [
        (None, cuts.vbus),
        (Some(Kind::Data), cuts.data),
        (Some(Kind::Sideband), cuts.has_sbu()),
    ];
    let dip = Dip::new("Off time", about, secs, scale).ticks(&CYCLE_TICKS);
    let dip = rows.into_iter().fold(dip, |dip, (kind, falls)| dip.line(kind, falls));
    let dip = dip.state(cycling.cloned().unwrap_or_else(|| device.state()));
    let marks = if cycling.is_some() {
        State::not_now("A power cycle is running.")
    } else {
        device.state()
    };
    let (button, dip) = Section::new(sign::CYCLE, "Power cycle").show_with(
        ui,
        |ui| ui.add(button),
        |ui| {
            let dip = dip.width(crate::rest(ui, DIP, DIP_NAMES));
            dip.show_with(ui, |ui| *cuts = lines(ui, *cuts, &marks))
        },
    );
    if let Some(wanted) = dip.wanted {
        match send::millis(rounded(Second::base(wanted))) {
            Ok(wanted) => *off = wanted,
            Err(why) => return Some(Ask::Refused(CYCLE, why)),
        }
    }
    button.clicked().then_some(Ask::Cycle(*cuts, *off))
}

/// Draws the marks of the lines `cuts`; gives back what is marked now.
fn lines(ui: &mut Ui, cuts: Cuts, state: &State) -> Cuts {
    let mut now = cuts;
    let vbus = Tick::new("VBUS", "The power of the plug.", cuts.vbus).state(state.clone()).show(ui);
    if let Some(vbus) = vbus.wanted {
        now = cuts.with_vbus(vbus);
    }
    let about = "The device leaves USB and comes back.";
    let data = Tick::new("D+ D−", about, cuts.data).kind(Kind::Data).state(state.clone()).show(ui);
    if let Some(data) = data.wanted {
        now = cuts.with_data(data);
    }
    let sbu_state = match state {
        State::Ready if !cuts.vbus => State::not_now("SBU is only let go together with VBUS."),
        State::Ready if cuts.data => State::not_now("The dongle always lets SBU go when it cuts VBUS and D+ D− together."),
        state => state.clone(),
    };
    let about = "Lets the SBU pins go, so that they do not feed the device while it is off.";
    let sbu = Tick::new("SBU", about, cuts.has_sbu()).kind(Kind::Sideband).state(sbu_state).show(ui);
    if let Some(sbu) = sbu.wanted {
        now = Cuts { sbu, ..cuts };
    }
    now
}

/// Draws the short pulse; gives back what was asked for.
pub(super) fn pulse(ui: &mut Ui, device: &DevicePanel<Power>, is_cycling: bool, length: &mut Micros<u32>) -> Option<Ask> {
    let secs = Second::from(*length).to_f64();
    let label = format!("Pulse {}", Number::secs(Some(secs)));
    let about = "Cuts VBUS for this long, to see how a device takes a dip.";
    let state = if is_cycling {
        State::not_now("A power cycle is running.")
    } else {
        action_state(device, PULSE, true)
    };
    let button = PanelButton::new(&label, about).width(BUTTON).state(state);
    let (shortest, longest) = PULSE_TIMES;
    let scale = Second::from(shortest).to_f64()..=Second::from(longest).to_f64();
    let about = "From 10 µs to 1 s. The answer says the real time and how late it began. Drag the end of the dip.";
    let dip = Dip::new("Pulse length", about, secs, scale).ticks(&PULSE_TICKS).state(device.state());
    let tokens = Tokens::of_ui(ui);
    let ink = if device.state() == State::Ready {
        tokens.colors.text
    } else {
        tokens.colors.text_muted
    };
    let (button, dip) = Section::new(sign::CYCLE, "Short pulse").show_with(
        ui,
        |ui| ui.add(button),
        |ui| {
            let dip = dip.width(crate::rest(ui, DIP, DIP_NAMES));
            dip.show_with(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(tokens.space.xl);
                    ui.label(RichText::new("VBUS").monospace().size(tokens.type_scale.small.size).color(ink));
                });
            })
        },
    );
    if let Some(wanted) = dip.wanted {
        match send::micros(rounded(Second::base(wanted))) {
            Ok(wanted) => *length = wanted,
            Err(why) => return Some(Ask::Refused(PULSE, why)),
        }
    }
    button.clicked().then_some(Ask::Pulse(*length))
}

/// The state of the button that sends `request`; one that cuts VBUS needs the plug to be on.
fn action_state(device: &DevicePanel<Power>, request: &str, cuts_vbus: bool) -> State {
    let power = device.model();
    if device.state() != State::Ready || device.is_waiting(request) || !cuts_vbus {
        device.state_of(request)
    } else if power.is_held() {
        State::not_now(HELD)
    } else if let Some(why) = device.missing("plug.vbus") {
        State::not_now(why)
    } else if power.vbus.is_none() {
        super::unread()
    } else if !power.is_on() {
        State::not_now("Plug VBUS is off, so there is nothing to cycle.")
    } else {
        device.state_of(request)
    }
}

/// Cuts `cuts` for `off`.
pub(super) fn send_cycle(device: &mut DevicePanel<Power>, cuts: Cuts, off: Millis<u32>) {
    let is_stretched = cuts.vbus && off < VBUS_CUT_MIN;
    device.send(CYCLE, move |device| async move {
        let off = Second::from(off);
        let state = if cuts.data {
            device.ask::<_, VbusState, PowerError>("plug.usb_cycle", &(off, cuts.vbus)).await
        } else {
            device.ask::<_, VbusState, PowerError>("plug.vbus_cycle", &(off, cuts.sbu, None::<Second>)).await
        };
        let state = state.map_err(words::told)?;
        let time = Number::secs(Some(off.to_f64()));
        match (cuts.vbus, state) {
            (true, VbusState::On) if is_stretched => Ok("The device was off for about 28 ms, the shortest cycle.".to_owned()),
            (true, VbusState::On) => Ok(format!("The device was off for {time}.")),
            (true, state) => Err(Failed::new(format!("VBUS did not come back after {time}. It is {}", state_text(state)))),
            (false, _) => Ok(format!("The device was off USB for {time}.")),
        }
    });
}

/// Cuts VBUS for `length`.
pub(super) fn send_pulse(device: &mut DevicePanel<Power>, length: Micros<u32>) {
    device.send(PULSE, move |device| async move {
        let args = (Second::from(length), None::<Second>);
        let pulse: VbusPulse = device.ask::<_, _, PowerError>("plug.vbus_pulse", &args).await.map_err(words::told)?;
        let (time, late) = (measured(&pulse.off), Number::secs(Some(pulse.late.to_f64())));
        match pulse.state {
            VbusState::On => Ok(format!("VBUS was cut for {time}, {late} late.")),
            state => Err(Failed::new(format!("VBUS did not come back after {time}. It is {}", state_text(state)))),
        }
    });
}

/// A measured time to the microsecond: `1.003 ms`.
fn measured(time: &Second) -> Number {
    let value = Some(time.to_f64());
    if value < Some(Second::from(IN_MILLIS_FROM).to_f64()) {
        Number::secs(value)
    } else {
        Number::of(value, SecondUnit::EXPR, Prefix::Milli, 3)
    }
}

/// `time`, which is above zero, to two digits.
fn rounded(time: Second) -> Second {
    let plain = time.to_f64();
    if !plain.is_normal() {
        return time;
    }
    let step = 10_f64.powf(plain.log10().floor() - 1.0);
    Second::base((plain / step).round() * step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cycle_always_cuts_vbus_or_data() {
        let none = Cuts::default().with_vbus(false);
        assert_eq!(none, Cuts { vbus: false, data: true, sbu: false });
        assert_eq!(none.with_data(false), Cuts::default());
    }

    #[test]
    fn sbu_goes_with_vbus() {
        let both = Cuts::default().with_data(true);
        assert!(both.has_sbu());
        assert!(!both.with_vbus(false).has_sbu());
        assert!(!Cuts::default().has_sbu());
    }

    #[test]
    fn a_dragged_time_has_two_digits() {
        assert!((rounded(Second::base(0.5123)).to_f64() - 0.51).abs() < 1e-9);
        assert!((rounded(Second::base(0.000_012_7)).to_f64() - 0.000_013).abs() < 1e-12);
    }
}
