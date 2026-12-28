//! The Power panel (PWR-1): the way of the power to the plug with its switch, the guard's three limits, the power
//! cycle, the short pulse, and the two contacts of the header. Under the switch stands when it goes off by itself.

mod auto_off;
mod cycle;
mod guard;

use auto_off::AutoOff;
use core::time::Duration;
use cycle::Cuts;
use egui::Ui;
use exact_units::units::Volt as VoltUnit;
use exact_units::{Prefix, Unit as _};
use portwright_api::{DataPath, PowerError, VbusMode, VbusState};
use sw_device_panels::{DevicePanel, DeviceView};
use sw_panels::Failed;
use sw_portwright::power::{HELD, Limits, Power, state_text, trip_reason, trip_word};
use sw_portwright::send::NotSendable;
use sw_portwright::words;
use ve_device::{ContactBox, Flow, Number, PlugEnd, Section, State, Wire, WireSwitch, block, sign, wire_row};
use ve_theme::Tokens;
use ww_si::{Micros, Millis};

sw_device_panels::role_panel! {
    kind: "portwright-power",
    title: "Power",
    about: "VBUS of the plug and of the header, and the relay: switch, cycle, pulse.",
    traits: [("portwright_api", "Plug"), ("portwright_api", "Header")],
    view: PowerView,
}

/// The requests of the panel, by the names their controls ask after.
const SWITCH: &str = "plug.vbus_mode";
const LIMITS: &str = "the limits of plug.vbus_mode";
const HEADER: &str = "header.vbus_sw_mode";
const RELAY: &str = "header.relay";

/// How often a running power cycle is drawn.
const PROGRESS_EVERY: Millis<u32> = Millis::new(33);

/// What the person asked for.
#[derive(Debug, Clone, PartialEq)]
enum Ask {
    /// The plug's switch on with these limits, or off.
    Switch(VbusMode),
    /// Other limits for the plug's switch, which is on.
    Limits(VbusMode),
    /// The plug off by itself after this time, or never.
    OffAfter(Option<Millis<u32>>),
    /// These lines cut for this long.
    Cycle(Cuts, Millis<u32>),
    /// VBUS cut for this long.
    Pulse(Micros<u32>),
    /// The header's switch on with its limit, or off.
    Header(VbusMode),
    /// The relay's contact closed or open.
    Relay(bool),
    /// A value for this request that the dongle cannot read: nothing is sent.
    Refused(&'static str, NotSendable),
}

/// The Power panel, with what the next request will say.
struct PowerView {
    /// Limits set while the switch is off: they go out with the next switching on.
    draft: Option<Limits>,
    /// The countdown to the plug's end.
    auto_off: AutoOff,
    /// What a power cycle cuts.
    cuts: Cuts,
    /// How long a power cycle cuts it.
    off: Millis<u32>,
    /// How long a pulse is.
    pulse: Micros<u32>,
    /// When the dongle said that the running power cycle has cut its lines, on egui's clock.
    since: Option<Duration>,
}

impl Default for PowerView {
    fn default() -> Self {
        Self {
            draft: None,
            auto_off: AutoOff::default(),
            cuts: Cuts::default(),
            off: Millis::new(500),
            pulse: Micros::new(1_000),
            since: None,
        }
    }
}

impl DeviceView for PowerView {
    type Model = Power;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Power>) -> Vec<Ask> {
        let mut asks = Vec::new();
        let power = device.model();
        if power.is_on() {
            self.draft = None;
        }
        let limits = self.draft.unwrap_or(power.limits);
        let cycling = self.cycling(ui, device);
        let cut = cut_note(device, &limits);
        let card = match &cut {
            Some((matter, then)) => device.card(ui).trouble(matter, then),
            None => device.card(ui),
        };
        card.show(ui, |ui| {
            let switch = switch_state(device, &limits, cycling.as_ref().filter(|_| self.cuts.vbus));
            block(ui, |ui| {
                path(ui, device, (&limits, switch), &mut asks);
                asks.extend(self.auto_off.show(ui, device));
            });
            match guard::show(ui, device, &limits, cycling.is_some() || device.is_waiting(cycle::PULSE)) {
                Some(Ok(wanted)) if power.is_on() => asks.push(asked(LIMITS, wanted.mode(), Ask::Limits)),
                Some(Ok(wanted)) => self.draft = Some(wanted),
                Some(Err(why)) => asks.push(Ask::Refused(LIMITS, why)),
                None => {}
            }
            asks.extend(cycle::cycle(ui, device, cycling.as_ref(), (&mut self.cuts, &mut self.off)));
            asks.extend(cycle::pulse(ui, device, cycling.is_some(), &mut self.pulse));
            header(ui, device, &mut asks);
        });
        asks
    }

    fn send(device: &mut DevicePanel<Power>, ask: Ask) {
        match ask {
            Ask::Refused(request, why) => device.refuse(request, &why),
            Ask::Switch(mode) => write_mode(device, (SWITCH, "plug.vbus_mode"), mode, "Plug VBUS is switched"),
            Ask::Limits(mode) => write_mode(device, (LIMITS, "plug.vbus_mode"), mode, "Plug VBUS stays"),
            Ask::Header(mode) => write_mode(device, (HEADER, "header.vbus_sw_mode"), mode, "Header VBUS is switched"),
            Ask::OffAfter(after) => auto_off::send(device, after),
            Ask::Relay(is_closed) => device.send(RELAY, move |device| async move {
                device.set("header.relay", &is_closed).await?;
                Ok::<_, Failed>(
                    if is_closed {
                        "The relay is asked to close."
                    } else {
                        "The relay is asked to open."
                    }
                    .to_owned(),
                )
            }),
            Ask::Cycle(cuts, off) => cycle::send_cycle(device, cuts, off),
            Ask::Pulse(off) => cycle::send_pulse(device, off),
        }
    }

    fn stats(power: &Power) -> Vec<(String, String)> {
        let vbus = power.vbus.map_or_else(|| "–".to_owned(), state_text);
        let amps = Number::amps(power.meter.reading.as_ref().map(|reading| reading.current.to_f64()));
        vec![("VBUS".to_owned(), vbus), ("current".to_owned(), amps.to_string())]
    }
}

impl PowerView {
    /// How far the running power cycle is; `None` while none runs. The dongle times the cycle and answers at its end:
    /// this is the time since it said that the lines are cut. Before that the cycle is only asked for.
    fn cycling(&mut self, ui: &Ui, device: &DevicePanel<Power>) -> Option<State> {
        if !device.is_waiting(cycle::CYCLE) || device.state() != State::Ready {
            self.since = None;
            return None;
        }
        let power = device.model();
        let is_cut = if self.cuts.vbus {
            power.vbus == Some(VbusState::Off)
        } else {
            power.data == Some(DataPath::Cut)
        };
        if self.since.is_none() && !is_cut {
            return Some(device.state_of(cycle::CYCLE));
        }
        let now = Duration::try_from_secs_f64(sw_across::time(ui.ctx())).unwrap_or_default();
        let since = *self.since.get_or_insert(now);
        let off = Duration::from_millis(self.off.get().into());
        let passed = now.saturating_sub(since).min(off);
        ui.ctx().request_repaint_after(Duration::from_millis(PROGRESS_EVERY.get().into()));
        let word = format!("off {}", Number::secs(Some(passed.as_secs_f64())));
        Some(State::busy(word).at(passed.as_secs_f32() / off.as_secs_f32().max(f32::MIN_POSITIVE)))
    }
}

/// The mode of a switch that goes on with `limits`, or off.
fn switched(on: bool, limits: &Limits) -> Result<VbusMode, NotSendable> {
    if on { limits.mode() } else { Ok(VbusMode::ForceOff) }
}

/// What `ask` makes of `mode` for the request `request`; its refusal when `mode` cannot be sent.
fn asked(request: &'static str, mode: Result<VbusMode, NotSendable>, ask: fn(VbusMode) -> Ask) -> Ask {
    mode.map_or_else(|why| Ask::Refused(request, why), ask)
}

/// Writes `mode` to the property `name` as the request `request`; `done` starts the sentence that says it was taken.
fn write_mode(device: &mut DevicePanel<Power>, (request, name): (&'static str, &'static str), mode: VbusMode, done: &'static str) {
    device.send(request, move |device| async move {
        device.write::<_, PowerError>(name, &mode).await.map_err(words::told)?;
        Ok::<_, Failed>(match Limits::of(&mode) {
            Some(limits) => format!("{done} on and cuts above {}.", volts(Some(limits.voltage.to_f64()), 1)),
            None => format!("{done} off."),
        })
    });
}

/// What cut the plug's VBUS and what to do about it, for the panel's foot; `None` while nothing did.
fn cut_note(device: &DevicePanel<Power>, limits: &Limits) -> Option<(String, &'static str)> {
    if device.state() != State::Ready {
        return None;
    }
    let power = device.model();
    let matter = match power.vbus? {
        VbusState::Tripped(trip) => format!("Cut: {}.", trip_word(trip)),
        VbusState::Fault => "Plug VBUS went off on its own.".to_owned(),
        _ => return None,
    };
    let then = if power.is_held() {
        "Switch the PD source off first."
    } else if power.is_above(limits) {
        "Waits for the voltage to fall."
    } else {
        "A click on the switch arms it."
    };
    Some((matter, then))
}

/// The state of the plug's switch; `cycling` is the power cycle that holds it off.
fn switch_state(device: &DevicePanel<Power>, limits: &Limits, cycling: Option<&State>) -> State {
    if let Some(cycling) = cycling {
        return cycling.clone();
    }
    let power = device.model();
    if device.state() == State::Ready && power.is_held() {
        return State::not_now(HELD);
    }
    // both write the mode: the one that arrives last would win
    if device.is_waiting(LIMITS) {
        return device.state_of(LIMITS);
    }
    match contact_state(device, (SWITCH, "plug.vbus"), power.mode.is_some(), power.vbus) {
        State::Ready if matches!(power.vbus, Some(VbusState::Off | VbusState::TimeUp)) && power.is_above(limits) => {
            State::not_now(above(power, limits))
        }
        state => state,
    }
}

/// The state of a VBUS switch that says `vbus` in the property `name` and is driven by the property `mode`, which the
/// device has said or not, `is_mode_read`.
fn contact_state(device: &DevicePanel<Power>, (mode, name): (&str, &str), is_mode_read: bool, vbus: Option<VbusState>) -> State {
    if let Some(why) = device.missing(name) {
        return State::not_now(why);
    }
    settled(device.known(mode), is_mode_read, vbus)
}

/// The state of a VBUS switch that says `vbus`, where its mode is `asked` for and was read or not, `is_mode_read`.
fn settled(asked: State, is_mode_read: bool, vbus: Option<VbusState>) -> State {
    match (asked, vbus) {
        (State::Ready, _) if !is_mode_read => unread(),
        // a cut goes before an older refusal, which the panel's foot says
        (State::Ready, _) | (State::Trouble { .. }, Some(VbusState::Tripped(_) | VbusState::Fault)) => vbus_state(vbus),
        (asked, _) => asked,
    }
}

/// Why the switch stays off while the computer's VBUS is above the limit.
fn above(power: &Power, limits: &Limits) -> String {
    let now = volts(power.meter.reading.as_ref().map(|reading| reading.vbus_in.to_f64()), 2);
    let limit = volts(Some(limits.voltage.to_f64()), 1);
    format!("The computer side has {now}, above the limit of {limit}.")
}

/// The state of what the dongle has not said yet.
fn unread() -> State {
    State::unread("Not read from the dongle yet.")
}

/// What a switch that says `vbus` looks like.
fn vbus_state(vbus: Option<VbusState>) -> State {
    match vbus {
        None => unread(),
        Some(VbusState::On | VbusState::Off | VbusState::TimeUp) => State::Ready,
        Some(VbusState::Tripped(trip)) => State::trouble("tripped", trip_reason(trip)),
        Some(VbusState::Fault) => State::trouble("fault", "The switch went off on its own, or a debugger stopped the dongle."),
        Some(VbusState::Unknown(_)) => State::warning("unknown", "The dongle's firmware is newer than this app."),
    }
}

/// Whether the contact of a switch that says `vbus` is closed; `None` while that is not known.
fn is_closed(vbus: Option<VbusState>) -> Option<bool> {
    match vbus? {
        VbusState::On => Some(true),
        VbusState::Unknown(_) => None,
        VbusState::Off | VbusState::TimeUp | VbusState::Fault | VbusState::Tripped(_) => Some(false),
    }
}

/// What a click on the plug's switch does.
fn about_switch(power: &Power, limits: &Limits) -> &'static str {
    match power.vbus {
        Some(VbusState::On) => "The device has power. A click cuts it.",
        Some(VbusState::Tripped(_) | VbusState::Fault) if power.is_above(limits) => {
            "It can switch on once the computer's VBUS is below the limit."
        }
        Some(VbusState::Tripped(_) | VbusState::Fault) => "A click arms the guard again and switches on.",
        Some(VbusState::TimeUp) => "The time set for plug VBUS ran out. A click gives the device power again.",
        _ => "The device has no power. A click gives it power.",
    }
}

/// The way of the power from the computer to the device, with the plug's switch in it.
fn path(ui: &mut Ui, device: &DevicePanel<Power>, (limits, switch): (&Limits, State), asks: &mut Vec<Ask>) {
    let power = device.model();
    let state = device.state();
    let reading = power.meter.reading.as_ref();
    let computer = volts(reading.map(|reading| reading.vbus_in.to_f64()), 2);
    let amps = Number::amps(reading.map(|reading| reading.current.to_f64()));
    let is_live = state == State::Ready;
    let comes_in = match reading {
        Some(_) if is_live && power.is_above(limits) => Flow::Trouble,
        Some(_) if is_live => Flow::Live,
        _ => Flow::Idle,
    };
    let goes_out = if is_live && power.is_on() { Flow::Live } else { Flow::Idle };
    let (held, note) = if power.is_held() {
        ("held by the PD source", "PD")
    } else {
        ("", "")
    };
    let about = about_switch(power, limits);
    wire_row(ui, |ui| {
        ui.add(Wire::new(comes_in).from(&computer).state(&state).length(90.0).caption("computer"));
        let plug = WireSwitch::new("Plug VBUS", about, is_closed(power.vbus)).caption("plug VBUS");
        let clicked = plug.state(switch).show(ui);
        asks.extend(clicked.wanted.map(|on| asked(SWITCH, switched(on, limits), Ask::Switch)));
        ui.add(Wire::new(goes_out).number(&amps).state(&state).length(152.0).caption(held).arrow());
        ui.add(PlugEnd::new(goes_out).caption("device").note(note));
    });
}

/// The two contacts of the header.
fn header(ui: &mut Ui, device: &DevicePanel<Power>, asks: &mut Vec<Ask>) {
    let power = device.model();
    let limit = header_limit(power);
    Section::new(sign::PINS, "Header").show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = Tokens::of_ui(ui).space.l;
            let about = format!("The computer's own VBUS, not a regulated 5 V. Cut above {limit}. Its current is not measured.");
            let rating = format!("≤ {limit}");
            let state = contact_state(device, (HEADER, "header.vbus_sw"), power.header_mode.is_some(), power.header_vbus);
            let vbus = ContactBox::new("VBUS out", &about, is_closed(power.header_vbus)).place("pin 10").rating(&rating);
            let clicked = vbus.state(state).show(ui);
            asks.extend(clicked.wanted.map(|on| asked(HEADER, switched(on, &power.header_limits), Ask::Header)));
            let about = "An isolated contact for up to 60 V and 0.55 A.";
            let relay = ContactBox::new("Relay", about, power.relay).words("closed", "open").place("pins 11 and 12");
            let state = match device.known(RELAY) {
                State::Ready if power.relay.is_none() => unread(),
                asked => asked,
            };
            let asked = relay.rating("60 V").state(state).show(ui);
            asks.extend(asked.wanted.map(Ask::Relay));
        });
    });
}

/// The limit of the header's switch; none is said before the mode is read, as it would be a guess.
fn header_limit(power: &Power) -> Number {
    volts(power.header_mode.as_ref().map(|_| power.header_limits.voltage.to_f64()), 1)
}

/// A voltage with `decimals`: the third one is noise here.
fn volts(volts: Option<f64>, decimals: u8) -> Number {
    Number::of(volts, VoltUnit::EXPR, Prefix::Unit, decimals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_takes_no_click_before_its_mode_is_read() {
        assert_eq!(settled(State::Ready, false, Some(VbusState::Off)), unread());
        assert_eq!(settled(State::Ready, true, None), unread());
        assert_eq!(settled(State::Ready, true, Some(VbusState::Off)), State::Ready);
    }

    #[test]
    fn the_header_says_no_limit_before_its_mode_is_read() {
        let mut power = Power::default();
        assert_eq!(header_limit(&power).to_string(), "– V");
        power.header_mode = Some(VbusMode::ForceOff);
        assert_eq!(header_limit(&power).to_string(), "5.5 V");
    }
}
