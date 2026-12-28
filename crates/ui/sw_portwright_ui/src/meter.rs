//! The Meter panel: current, VBUS and power as lanes, the totals, and how a value is averaged and marked.
//!
//! The pattern of every panel here: the data is [Meter], `draw` draws it and collects what the person asked for as
//! `Ask`s, `send` sends each to the dongle. The panel changes only when the dongle has answered.

use egui::{Align, Layout, Ui, vec2};
use exact_units::units::{Ampere as AmpereUnit, Volt as VoltUnit};
use exact_units::{Prefix, Unit as _};
use portwright_api::{MeterDeadband, MeterError};
use sw_device_panels::{DevicePanel, DeviceView};
use sw_lane_ui::PanelLane;
use sw_live::{LiveItem, OwnValue};
use sw_panels::Failed;
use sw_portwright::meter::{Meter, Taken, WINDOWS};
use sw_portwright::send::{self, NotSendable};
use sw_portwright::words;
use ve_device::{Kind, LimitBar, Number, PanelButton, Section, Value, block, row, row_with, sign};
use ww_si::{Ampere, Second, Volt};

use crate::{UNIT, rest, within};

sw_device_panels::role_panel! {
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

/// The live values of the lanes: the dongle's reading, and the power the panel makes of each.
const READINGS: &str = "meter.reading";
const POWER: &str = "meter.power";

/// The least width of a lane, which has the rest of its row, and its height.
const LANE: egui::Vec2 = vec2(200.0, 40.0);
/// The room of a value and its unit before a lane: that of the current, which is written large.
const READING: f32 = 104.0;
/// A current this small in either direction is noise, in amperes: the smallest move the dongle marks by default.
const NOISE: f64 = 0.01;
/// The least a lane reaches from zero, in amperes, volts and watts, so noise stays small in it.
const REACHES: (f64, f64, f64) = (0.02, 1.0, 0.1);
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

/// The Meter panel; nothing is typed in it.
#[derive(Default)]
struct MeterView {
    /// The live values of its lanes, named with the first frame.
    items: Option<Items>,
    /// The last reading whose power is on the lane.
    put: Option<Taken>,
}

/// The live values the lanes show.
struct Items {
    readings: LiveItem,
    power: LiveItem,
}

impl Items {
    /// Those of the dongle under `role`.
    fn of(role: &str) -> Self {
        let item = |name: &str| LiveItem { role: role.to_owned(), name: name.to_owned() };
        Self { readings: item(READINGS), power: item(POWER) }
    }
}

impl MeterView {
    /// Puts the power of each reading that came since the last frame on its lane, at the time of the reading.
    fn put_powers(&mut self, device: &DevicePanel<Meter>) {
        let last = self.put.clone();
        let mut powers = device.model().powers_after(last.as_ref()).peekable();
        if powers.peek().is_none() {
            return;
        }
        let Some(mut feeder) = device.feeder() else { return };
        for (taken, power) in powers {
            // the feeder placed the dongle's clock by the reading itself
            if let Some(at) = feeder.at(taken.at) {
                feeder.put(POWER, OwnValue::Power(power), at);
            }
            self.put = Some(taken);
        }
    }
}

impl DeviceView for MeterView {
    type Model = Meter;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Meter>) -> Vec<Ask> {
        self.put_powers(device);
        let items = self.items.get_or_insert_with(|| Items::of(&device.place().role));
        let mut asks = Vec::new();
        device.card(ui).show(ui, |ui| {
            block(ui, |ui| lanes(ui, device, items));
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
fn lanes(ui: &mut Ui, device: &DevicePanel<Meter>, items: &Items) {
    let meter = device.model();
    let reading = meter.reading.as_ref();
    let amps = reading.map(|reading| reading.current.to_f64());
    let about = "Current to the device, over the last 8 s. It is negative when the device feeds the computer.";
    let current = Value::new("current", about, Number::amps(amps)).big();
    let amperes = PanelLane::new("current", &items.readings).field("current").reach(Some(REACHES.0));
    lane(ui, device, "current", (current, amperes));
    row_with(ui, "", NAME, |ui| ui.weak(direction(amps)));
    let about = "On the computer side of the switch, so it is measured with the plug off too.";
    let volts = Number::volts(reading.map(|reading| reading.vbus_in.to_f64()));
    let vbus = Value::new("VBUS in", about, volts);
    let vbus_in = PanelLane::new("VBUS in", &items.readings).field("vbus_in").reach(Some(REACHES.1));
    lane(ui, device, "VBUS in", (vbus, vbus_in));
    let watts = Number::watts(meter.power().map(|power| power.to_f64()));
    let power = Value::new("power", "VBUS in times the current.", watts);
    lane(ui, device, "power", (power, PanelLane::new("power", &items.power).reach(Some(REACHES.2))));
}

/// Who feeds whom at a current of `amps`.
fn direction(amps: Option<f64>) -> &'static str {
    match amps {
        None => "Nothing is measured yet.",
        Some(amps) if amps < -NOISE => "The device feeds the computer.",
        Some(amps) if amps > NOISE => "The computer feeds the device.",
        Some(_) => "Next to no current: noise.",
    }
}

/// The row `name`: a value and the lane with its last seconds, which has the rest of the row.
fn lane(ui: &mut Ui, device: &DevicePanel<Meter>, name: &str, (value, lane): (Value<'_>, PanelLane<'_>)) {
    row_with(ui, name, NAME, |ui| {
        let size = vec2(rest(ui, LANE.x, READING), LANE.y);
        ui.add(value.digits_width(DIGITS).state(device.state()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            lane.size(size).refused(device.missing(READINGS)).show(ui, device.lanes());
        });
    });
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
    fn the_line_under_the_current_always_says_who_feeds_whom() {
        let said = [None, Some(-0.12), Some(-0.004), Some(0.0), Some(0.01), Some(0.12)].map(direction);
        assert_eq!(said[0], "Nothing is measured yet.");
        assert_eq!(said[1], "The device feeds the computer.");
        assert_eq!(said[2..5], ["Next to no current: noise."; 3], "under 10 mA in either direction");
        assert_eq!(said[5], "The computer feeds the device.");
    }
}
