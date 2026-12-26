//! The Meter panel: current, VBUS and power as lanes, the totals, and how a value is averaged and marked.
//!
//! The pattern of every panel here: the data is [Meter], `draw` draws it and collects what the person asked for as
//! `Ask`s, `send` sends each to the dongle. The panel changes only when the dongle has answered.

use egui::{Align, Layout, Ui, vec2};
use exact_units::units::{Ampere as AmpereUnit, Volt as VoltUnit};
use exact_units::{Prefix, Unit as _};
use portwright_api::{MeterDeadband, MeterError};
use sw_panels::{DevicePanel, DeviceView, Failed};
use sw_portwright::meter::{Meter, WINDOWS};
use sw_portwright::send::{self, NotSendable};
use sw_portwright::words;
use ve_device::{Kind, Lane, LimitBar, Number, PanelButton, Section, State, Value, block, row, row_with, sign};
use ww_si::{Ampere, Second, Volt};

use crate::{UNIT, rest, within};

sw_panels::role_panel! {
    kind: "portwright-meter",
    title: "Meter",
    about: "Voltage, current and power of the plug, and the totals since the last reset.",
    traits: [("portwright_api", "PowerMeter")],
    view: MeterView,
}

/// The requests of the panel, by the names their controls ask after.
const RESET: &str = "meter.reset";
const WINDOW: &str = "meter.window";
const DEADBAND: &str = "meter.deadband";

/// The least width of a lane, which has the rest of its row, and its height.
const LANE: egui::Vec2 = vec2(200.0, 40.0);
/// The room of a value and its unit before a lane: that of the current, which is written large.
const READING: f32 = 104.0;
/// A current this small in either direction is noise, in amperes: the smallest move the dongle marks by default.
const NOISE: f64 = 0.01;
/// The least a lane reaches up to, in amperes, volts and watts, so noise stays small in it.
const TOPS_LEAST: (f32, f32, f32) = (0.02, 1.0, 0.1);
/// The room of a lane's name.
const NAME: f32 = 56.0;
/// The room of a value's digits.
const DIGITS: f32 = 58.0;
/// The least width of a bar that sets a value, and the room of the value after it.
const BAR: f32 = 160.0;
const SET: f32 = 62.0 + UNIT;
/// How far the deadband goes, in volts and in amperes.
const DEADBAND_TOPS: (f64, f64) = (0.1, 0.05);

/// What the person asked for.
#[derive(Debug, Clone, PartialEq)]
enum Ask {
    /// The totals to start anew.
    Reset,
    /// This averaging window.
    Window(Second),
    /// These smallest moves.
    Deadband(MeterDeadband),
    /// A value for this request that the dongle cannot read: nothing is sent.
    Refused(&'static str, NotSendable),
}

/// The Meter panel; nothing is typed in it, so it keeps nothing.
#[derive(Default)]
struct MeterView;

impl DeviceView for MeterView {
    type Model = Meter;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Meter>) -> Vec<Ask> {
        let mut asks = Vec::new();
        device.card(ui).show(ui, |ui| {
            block(ui, |ui| lanes(ui, device));
            totals(ui, device, &mut asks);
            window(ui, device, &mut asks);
            deadband(ui, device, &mut asks);
        });
        asks
    }

    fn send(device: &mut DevicePanel<Meter>, ask: Ask) {
        match ask {
            Ask::Refused(request, why) => device.refuse(request, &why),
            Ask::Reset => device.send(RESET, |device| async move {
                device.call::<_, ()>("meter.reset_totals", &()).await?;
                Ok("The totals start at zero.".to_owned())
            }),
            Ask::Window(window) => device.send(WINDOW, |device| async move {
                device.write::<_, MeterError>("meter.window", &window).await.map_err(words::told)?;
                Ok::<_, Failed>(format!("One value is averaged over {}.", Number::secs(Some(window.to_f64()))))
            }),
            Ask::Deadband(deadband) => device.send(DEADBAND, |device| async move {
                device.write::<_, MeterError>("meter.deadband", &deadband).await.map_err(words::told)?;
                Ok::<_, Failed>("The timeline marks moves larger than that.".to_owned())
            }),
        }
    }

    fn stats(meter: &Meter) -> Vec<(String, String)> {
        let amps = Number::amps(meter.reading.as_ref().map(|reading| reading.current.to_f64()));
        vec![("current".to_owned(), amps.to_string())]
    }
}

/// Current, VBUS in and power, each its value and its last seconds. The rows stay where they are whatever is measured.
fn lanes(ui: &mut Ui, device: &DevicePanel<Meter>) {
    let meter = device.model();
    let reading = meter.reading.as_ref();
    let amps = reading.map(|reading| reading.current.to_f64());
    let about = "Current to the device, over the last 8 s. It is negative when the device feeds the computer.";
    let current = Value::new("current", about, Number::amps(amps)).big();
    lane(ui, (current, Kind::Current), (&meter.trace.current(), TOPS_LEAST.0), device.state());
    row_with(ui, "", NAME, |ui| ui.weak(direction(amps)));
    let about = "On the computer side of the switch, so it is measured with the plug off too.";
    let volts = Number::volts(reading.map(|reading| reading.vbus_in.to_f64()));
    let vbus = (Value::new("VBUS in", about, volts), Kind::Voltage);
    lane(ui, vbus, (&meter.trace.vbus_in(), TOPS_LEAST.1), device.state());
    let watts = Number::watts(meter.power().map(|power| power.to_f64()));
    let power = Value::new("power", "VBUS in times the current.", watts);
    lane(ui, (power, Kind::Power), (&meter.trace.power(), TOPS_LEAST.2), device.state());
}

/// Who feeds whom at a current of `amps`.
fn direction(amps: Option<f64>) -> &'static str {
    match amps {
        None => "Nothing is measured yet.",
        Some(amps) if amps < -NOISE => "The device feeds the computer.",
        Some(amps) if amps > NOISE => "The computer feeds the device.",
        Some(_) => "Next to no current.",
    }
}

/// One value with its trace, whose lane reaches at least up to `least`. What flows back is under the line at zero.
fn lane(ui: &mut Ui, (value, kind): (Value<'_>, Kind), (trace, least): (&[f32], f32), state: State) {
    let (bottom, top) = span(trace, least);
    let (name, about) = kind_words(kind);
    row_with(ui, name, NAME, |ui| {
        let size = vec2(rest(ui, LANE.x, READING), LANE.y);
        ui.add(value.digits_width(DIGITS).state(state.clone()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(Lane::new(name, about).trace(kind, trace, top).bottom(bottom).size(size).state(state));
        });
    });
}

/// From where to where a lane of `trace` goes: round values that hold while the samples move, at least up to `least`,
/// and under zero only for what is more than half of it.
fn span(trace: &[f32], least: f32) -> (f32, f32) {
    let highest = trace.iter().copied().fold(0.0, f32::max);
    let lowest = trace.iter().copied().fold(0.0, f32::min);
    let bottom = if -lowest > least / 2.0 { -round_up(-lowest, least) } else { 0.0 };
    (bottom, round_up(highest, least))
}

/// The first of `least` times 1, 2, 5, 10, 20, 50 and so on that is not under `value`.
fn round_up(value: f32, least: f32) -> f32 {
    let mut decade = least;
    while value > 10.0 * decade {
        decade *= 10.0;
    }
    let steps = [1.0, 2.0, 5.0, 10.0].map(|times| times * decade);
    steps.into_iter().find(|step| value <= *step).unwrap_or(value)
}

/// The name of the lane of `kind` and what it shows.
fn kind_words(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Current => ("current", "The last 8 s of the current."),
        Kind::Voltage => ("VBUS in", "The last 8 s of VBUS."),
        _ => ("power", "The last 8 s of the power."),
    }
}

/// Charge, energy, peak and time since the last reset.
fn totals(ui: &mut Ui, device: &DevicePanel<Meter>, asks: &mut Vec<Ask>) {
    let totals = device.model().totals.as_ref();
    let about = "Charge, energy, time and peak start again at zero. The recording keeps the old values.";
    let reset = PanelButton::new("Reset", about).state(device.state_of(RESET));
    let charge = milli_hours(totals.map(|t| t.charge.to_f64()), "mAh");
    let energy = milli_hours(totals.map(|t| t.energy.to_f64()), "mWh");
    let peak = Number::amps(totals.map(|t| t.peak_current.to_f64()));
    let time = Number::text(totals.map(|t| clock(t.since)), "");
    let every = "Every sample is counted, 1 600 a second, whatever the window is.";
    let values = [
        Value::new("charge", every, charge),
        Value::new("energy", every, energy),
        Value::new("peak", "The highest single sample. Peaks under 0.6 ms can be missed.", peak),
        Value::new("time", "Since the totals started.", time),
    ];
    let names = ["charge", "energy", "peak", "time"];
    let (reset, ()) = Section::new(sign::RESET, "Totals").fact("back flow subtracted").show_with(
        ui,
        |ui| ui.add(reset),
        |ui| {
            within(ui, |ui| {
                ui.columns(names.len(), |columns| {
                    for ((ui, name), value) in columns.iter_mut().zip(names).zip(values) {
                        ui.weak(name);
                        ui.add(value.state(device.state()));
                    }
                });
            });
        },
    );
    asks.extend(reset.clicked().then_some(Ask::Reset));
}

/// `value`, in ampere seconds or joules, in thousandths of an hour's worth, written with `unit`.
fn milli_hours(value: Option<f64>, unit: &str) -> Number {
    let text = value.map(|value| format!("{:.2}", value / 3.6).replace('-', "\u{2212}"));
    Number::text(text, unit)
}

/// `time` as hours, minutes and seconds: `00:12:11`.
fn clock(time: Second) -> String {
    let whole = time.to_f64() as u64;
    format!("{:02}:{:02}:{:02}", whole / 3_600, whole / 60 % 60, whole % 60)
}

/// Over how long one value is averaged.
fn window(ui: &mut Ui, device: &DevicePanel<Meter>, asks: &mut Vec<Ask>) {
    let secs = device.model().window.map(|window| window.to_f64());
    let about = "Longer is calmer, shorter shows short peaks. The totals do not depend on it.";
    Section::new(sign::CYCLE, "Averaging window").show(ui, |ui| {
        row(ui, "one value", |ui| {
            let state = device.known(WINDOW);
            let [shortest, longest] = [WINDOWS.start(), WINDOWS.end()].map(|window| Second::from(*window).to_f64());
            let bar = LimitBar::new("Averaging window", about, Kind::Level, shortest..=longest).limit(secs);
            let asked = bar.written(|secs| Number::secs(Some(secs))).width(rest(ui, BAR, SET)).state(state.clone()).show(ui);
            ui.add(Value::new("Averaging window", about, Number::secs(secs)).state(state));
            asks.extend(
                asked
                    .wanted
                    .map(|wanted| send::secs(Second::base(wanted)).map_or_else(|why| Ask::Refused(WINDOW, why), Ask::Window)),
            );
        });
    });
}

/// How far a value must move to be marked.
fn deadband(ui: &mut Ui, device: &DevicePanel<Meter>, asks: &mut Vec<Ask>) {
    let deadband = device.model().deadband.as_ref();
    let state = device.known(DEADBAND);
    let volts = |volts| Number::of(volts, VoltUnit::EXPR, Prefix::Milli, 0);
    let amps = |amps| Number::of(amps, AmpereUnit::EXPR, Prefix::Milli, 0);
    let about = "Only the marks on the timeline get fewer. The totals count everything.";
    Section::new(sign::LOG, "Mark a new value when it moves by").show(ui, |ui| {
        let voltage = deadband.map(|deadband| deadband.voltage.to_f64());
        let current = deadband.map(|deadband| deadband.current.to_f64());
        let moved = |ui: &mut Ui, name, kind, (top, now): (f64, Option<f64>), written: fn(Option<f64>) -> Number| {
            row(ui, name, |ui| {
                let bar = LimitBar::new(name, about, kind, 0.0..=top)
                    .limit(now)
                    .width(rest(ui, BAR, SET))
                    .state(state.clone());
                let asked = bar.written(|value| written(Some(value))).show(ui);
                ui.add(Value::new(name, about, written(now)).state(state.clone()));
                asked.wanted
            })
        };
        let wanted_volts = moved(ui, "voltage", Kind::Voltage, (DEADBAND_TOPS.0, voltage), volts);
        let wanted_amps = moved(ui, "current", Kind::Current, (DEADBAND_TOPS.1, current), amps);
        // the two are one property: the one not moved is sent as it is
        let Some((voltage, current)) = voltage.zip(current) else { return };
        let made = |volts, amps| {
            Ok(MeterDeadband {
                voltage: send::volts(Volt::base(volts))?,
                current: send::amps(Ampere::base(amps))?,
            })
        };
        let asked = |volts, amps| made(volts, amps).map_or_else(|why| Ask::Refused(DEADBAND, why), Ask::Deadband);
        asks.extend(wanted_volts.map(|wanted| asked(wanted, current)));
        asks.extend(wanted_amps.map(|wanted| asked(voltage, wanted)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lane_keeps_its_span_while_the_samples_move() {
        assert_eq!(span(&[f32::NAN, -0.004, 0.003], 0.02), (0.0, 0.02), "noise around zero");
        assert_eq!(span(&[0.41, 0.44], 0.02), span(&[0.42, 0.48], 0.02));
        assert!((span(&[-0.25, 0.0], 0.02).0 + 0.4).abs() < 1e-6, "back flow is under zero");
        assert_eq!(span(&[5.1, 5.0], 1.0), (0.0, 10.0));
        assert_eq!(span(&[], 1.0), (0.0, 1.0));
    }
}
