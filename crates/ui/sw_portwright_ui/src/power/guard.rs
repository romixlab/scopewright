//! The guard of the plug's switch: voltage, current and power now, and the limit each is cut above.

use super::{LIMITS, volts};
use crate::{UNIT, rest};
use egui::{Align, Ui};
use exact_units::units::{Ampere as AmpereUnit, Watt as WattUnit};
use exact_units::{Prefix, Unit as _};
use portwright_api::{GuardTrip, VbusState};
use sw_panels::DevicePanel;
use sw_portwright::power::{Limits, Power, trip_reason};
use sw_portwright::send::{self, NotSendable};
use ve_device::{Kind, LimitBar, Live, Number, Section, State, Value, row_with, sign};
use ve_theme::Tokens;
use ww_si::{Ampere, Volt, Watt};

/// The room of the names and of a reading, the least of a bar, which has the rest of its row, and that of a limit.
const NAMES: f32 = 50.0;
const NOW: f32 = 45.0;
const BAR: f32 = 120.0;
const SET: f32 = 42.0;
/// How far beside a mark a click still only takes hold of it.
const GRAB: f32 = 3.0;
/// The room beside the rows of a section, on each side.
const ROWS_BESIDE: f32 = 12.0;

/// The right ends a bar can have, so that it does not move with every reading: volts, amperes, watts.
const VOLTAGE_TOPS: [f64; 3] = [6.5, 13.0, 22.0];
const CURRENT_TOPS: [f64; 9] = [0.05, 0.1, 0.2, 0.5, 1.0, 1.5, 2.0, 2.5, 3.5];
const POWER_TOPS: [f64; 8] = [0.5, 1.0, 2.5, 5.0, 10.0, 20.0, 40.0, 75.0];
/// From this share of a bar on, a limit that is not set stays so.
const UNSET_FROM: f64 = 0.985;

/// One row of the guard: a live value and the limit on it.
struct Row {
    /// What is measured and what the limit is called.
    names: (&'static str, &'static str),
    kind: Kind,
    about: String,
    /// The value at the right end of the bar.
    top: f64,
    live: Live,
    limit: Option<f64>,
    /// The smallest move of the limit.
    step: f64,
    /// How a reading and how a limit is written.
    reading: fn(Option<f64>) -> Number,
    setting: fn(Option<f64>) -> Number,
    /// What is wrong with the reading, and with the limit.
    reading_state: State,
    limit_state: State,
}

/// Draws the three limits, `limits`, on their live values; gives back the limits asked for, or why they cannot be sent.
pub(super) fn show(ui: &mut Ui, device: &DevicePanel<Power>, limits: &Limits, is_cycling: bool) -> Option<Result<Limits, NotSendable>> {
    let state = limit_state(device, is_cycling);
    let rows = [
        voltage(device, limits, &state),
        current(device, limits, &state),
        power(device, limits, &state),
    ];
    let mut wanted = None;
    // the heads, each at the edge of its column; the last one is at the right end of the digits
    let columns = [
        (100.0, Align::Max, "now"),
        (140.0, Align::Min, "last 8 s and peak"),
        (ui.available_width() - ROWS_BESIDE - UNIT, Align::Max, "cuts above"),
    ];
    Section::new(sign::METER, "Guard").columns(&columns).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for row in rows {
            let kind = row.kind;
            let Some(value) = draw(ui, row) else { continue };
            wanted = Some(match kind {
                Kind::Voltage => send::volts(Volt::base(value)).and_then(|wanted| limits.with_voltage(wanted)),
                Kind::Current => send::amps(Ampere::base(value)).and_then(|wanted| limits.with_current(wanted)),
                _ => send::watts(Watt::base(value)).and_then(|wanted| limits.with_power(wanted)),
            });
        }
    });
    wanted.filter(|wanted| wanted.as_ref() != Ok(limits))
}

/// The state every limit is in: the three are one property.
fn limit_state(device: &DevicePanel<Power>, is_cycling: bool) -> State {
    if device.state() != State::Ready {
        device.state()
    } else if device.model().is_held() {
        State::not_now("The PD source sets the limits: the offer plus 25 %.")
    } else if is_cycling {
        State::not_now("The dongle is cutting VBUS now.")
    } else if let Some(why) = device.missing(super::SWITCH) {
        State::not_now(why)
    } else if device.model().mode.is_none() {
        super::unread()
    } else if device.is_waiting(super::SWITCH) {
        // both write the mode: a limit that arrives after a switching off would switch on again
        device.state_of(super::SWITCH)
    } else {
        device.known_as(super::SWITCH, LIMITS)
    }
}

/// `state`, or in trouble when the guard cut the plug for one of `trips`.
fn tripped(device: &DevicePanel<Power>, state: &State, trips: &[GuardTrip]) -> State {
    match device.model().vbus {
        Some(VbusState::Tripped(trip)) if *state == State::Ready && trips.contains(&trip) => State::trouble("", trip_reason(trip)),
        _ => state.clone(),
    }
}

/// How the mark is used, by whether there is one.
fn how(limit: Option<f64>) -> &'static str {
    match limit {
        Some(_) => "Drag the mark to set the limit.",
        None => "No limit is set. Drag the hollow mark in from the right to set one.",
    }
}

/// The voltage row.
fn voltage(device: &DevicePanel<Power>, limits: &Limits, state: &State) -> Row {
    let power = device.model();
    let now = power.meter.reading.as_ref().map(|reading| reading.vbus_in.to_f64());
    // before the mode is read the limit is a guess, so none is drawn
    let limit = power.mode.as_ref().map(|_| limits.voltage.to_f64());
    let range = if limits.voltage.to_f64() > 5.5 {
        "Above 5.5 V: many USB devices do not survive that."
    } else {
        "Up to 21 V."
    };
    let is_above = device.state() == State::Ready && power.is_above(limits);
    Row {
        names: ("voltage", "Voltage limit"),
        kind: Kind::Voltage,
        about: format!("Checked before switching on and all the time after. {range} {}", how(limit)),
        top: top(&VOLTAGE_TOPS, now.unwrap_or(0.0).max(limits.voltage.to_f64())),
        live: Live { now, ..Live::default() },
        limit,
        step: 0.1,
        reading: |value| volts(value, 2),
        setting: |value| volts(value, 1),
        reading_state: if is_above {
            State::trouble("", "The computer's VBUS is above the limit.")
        } else {
            device.state()
        },
        limit_state: tripped(device, state, &[GuardTrip::OverVoltage]),
    }
}

/// The current row.
fn current(device: &DevicePanel<Power>, limits: &Limits, state: &State) -> Row {
    let meter = &device.model().meter;
    let limit = limits.current.map(|current| current.to_f64());
    let peak = meter.totals.as_ref().map(|totals| totals.peak_current.to_f64());
    let span = span(&meter.trace.current());
    let highest = span.map_or(0.0, |(_, highest)| highest).max(limit.unwrap_or(0.0));
    let about = "Checked every 15 ms, up to 3.3 A. Not a fuse: a short lasts until the next check.";
    Row {
        names: ("current", "Current limit"),
        kind: Kind::Current,
        about: format!("{about} Peak since the reset {}. {}", Number::amps(peak), how(limit)),
        top: top(&CURRENT_TOPS, 1.18 * highest),
        live: Live {
            now: meter.reading.as_ref().map(|reading| reading.current.to_f64()),
            span,
            peak,
        },
        limit,
        step: 0.01,
        reading: Number::amps,
        setting: |value| Number::of(value, AmpereUnit::EXPR, Prefix::Unit, 2),
        reading_state: device.state(),
        limit_state: tripped(device, state, &[GuardTrip::OverCurrent, GuardTrip::HardwareOverCurrent]),
    }
}

/// The power row.
fn power(device: &DevicePanel<Power>, limits: &Limits, state: &State) -> Row {
    let meter = &device.model().meter;
    let limit = limits.power.map(|power| power.to_f64());
    let span = span(&meter.trace.power());
    let highest = span.map_or(0.0, |(_, highest)| highest).max(limit.unwrap_or(0.0));
    Row {
        names: ("power", "Power limit"),
        kind: Kind::Power,
        about: format!("Follows the current limit until it is dragged. {}", how(limit)),
        top: top(&POWER_TOPS, 1.12 * highest),
        live: Live { now: meter.power().map(|power| power.to_f64()), span, peak: None },
        limit,
        step: 0.1,
        reading: Number::watts,
        setting: |value| Number::of(value, WattUnit::EXPR, Prefix::Unit, 1),
        reading_state: device.state(),
        limit_state: tripped(device, state, &[GuardTrip::OverPower]),
    }
}

/// The lowest and the highest of `trace`; `None` before the first reading.
fn span(trace: &[f32]) -> Option<(f64, f64)> {
    // before the first reading the samples are not numbers
    let measured = trace.iter().copied().filter(|sample| sample.is_finite());
    let lowest = measured.clone().reduce(f32::min)?;
    let highest = measured.reduce(f32::max)?;
    Some((lowest.into(), highest.into()))
}

/// The first of `tops` that `value` fits under; the last one when it fits under none.
fn top(tops: &[f64], value: f64) -> f64 {
    let fits = tops.iter().copied().find(|top| value < *top);
    fits.or_else(|| tops.last().copied()).unwrap_or(value)
}

/// Draws one row; gives back the limit asked for.
fn draw(ui: &mut Ui, row: Row) -> Option<f64> {
    let (name, limit_name) = row.names;
    let wanted = row_with(ui, name, NAMES, |ui| {
        ui.spacing_mut().item_spacing.x = Tokens::of_ui(ui).space.s;
        let now = Value::new(name, "Measured on the computer's side of the switch.", (row.reading)(row.live.now));
        ui.add(now.digits_width(NOW).state(row.reading_state));
        let width = rest(ui, BAR, SET + UNIT);
        let bar = LimitBar::new(limit_name, &row.about, row.kind, 0.0..=row.top).live(row.live).limit(row.limit);
        let asked = bar.written(|value| (row.setting)(Some(value))).width(width).state(row.limit_state.clone()).show(ui);
        let set = match (row.limit, &row.limit_state) {
            (None, state) if row.kind != Kind::Voltage && !matches!(state, State::Unread(_)) => {
                Value::new(limit_name, &row.about, Number::text(Some("none"), "")).quiet()
            }
            // the voltage always has a limit: without one it is not known
            _ => Value::new(limit_name, &row.about, (row.setting)(row.limit)),
        };
        ui.add(set.digits_width(SET).state(row.limit_state));
        let is_key = !asked.response.drag_stopped() && !asked.response.clicked();
        asked.wanted.map(|wanted| (wanted, is_key, width))
    });
    let (wanted, is_key, width) = wanted?;
    moved(row.limit, wanted, Scale { step: row.step, top: row.top, width }, is_key)
}

/// What a bar stands for: the smallest move of its limit, the value at its right end, and its width in points.
struct Scale {
    step: f64,
    top: f64,
    width: f32,
}

/// The limit `wanted` from `limit`: one step away by an arrow key, else where the pointer let the mark go. `None` when
/// that is where the mark was, or at the right end for a limit that is not set.
fn moved(limit: Option<f64>, wanted: f64, scale: Scale, is_key: bool) -> Option<f64> {
    let Scale { step, top, width } = scale;
    let untouched = f64::from(GRAB / width) * top;
    match limit {
        None => (wanted < UNSET_FROM * top).then_some(wanted),
        Some(limit) if is_key => Some(limit + step.copysign(wanted - limit)),
        Some(limit) if (wanted - limit).abs() < untouched => None,
        Some(_) => Some(wanted),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale(step: f64, top: f64) -> Scale {
        Scale { step, top, width: BAR }
    }

    #[test]
    fn an_arrow_key_is_one_step() {
        assert_eq!(moved(Some(2.0), 2.01, scale(0.5, 10.0), true), Some(2.5));
        assert_eq!(moved(Some(2.0), 1.2, scale(0.5, 10.0), true), Some(1.5));
        assert_eq!(moved(Some(2.0), 7.0, scale(0.5, 10.0), false), Some(7.0));
    }

    #[test]
    fn a_click_on_the_mark_moves_nothing() {
        assert_eq!(moved(Some(5.5), 5.43, scale(0.1, 6.5), false), None);
        assert_eq!(moved(Some(5.5), 5.5, scale(0.1, 6.5), false), None);
    }

    #[test]
    fn a_hollow_mark_left_at_the_end_sets_nothing() {
        assert_eq!(moved(None, 9.9, scale(0.1, 10.0), false), None);
        assert_eq!(moved(None, 5.0, scale(0.1, 10.0), false), Some(5.0));
    }

    #[test]
    fn a_bar_ends_above_its_values() {
        assert_eq!(top(&VOLTAGE_TOPS, 5.5), 6.5);
        assert_eq!(top(&VOLTAGE_TOPS, 9.1), 13.0);
        assert_eq!(top(&VOLTAGE_TOPS, 30.0), 22.0);
    }
}
