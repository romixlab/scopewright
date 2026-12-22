//! The Meter panel: current, VBUS and power as lanes, the totals, and how a value is averaged and marked.
//!
//! The pattern of every panel here: the data is [Meter], `draw` draws it and collects what the person asked for as
//! [Ask]s, `MeterPanel::send` sends each to the dongle. The panel changes only when the dongle has answered.

use egui::{Align, Layout, Ui, vec2};
use exact_units::units::{Ampere as AmpereUnit, Volt as VoltUnit};
use exact_units::{Prefix, Unit as _};
use portwright_api::{MeterDeadband, MeterError};
use sw_panels::{Api, DevicePanel, Failed, Place, RolePanel};
use sw_portwright::meter::{Meter, WINDOW_SECS};
use sw_portwright::words;
use ve_device::{Kind, Lane, LimitBar, Number, PanelButton, Section, State, Value, block, row, row_with, sign};
use ww_si::{Ampere, Second, Volt};

sw_panels::role_panel! {
    kind: "portwright-meter",
    title: "Meter",
    about: "Voltage, current and power of the plug, and the totals since the last reset.",
    traits: [("portwright_api", "PowerMeter")],
    open: |api, place| Box::new(MeterPanel::new(api, place)),
}

/// The requests of the panel, by the names their controls ask after.
const RESET: &str = "meter.reset";
const WINDOW: &str = "meter.window";
const DEADBAND: &str = "meter.deadband";

/// The room of a lane.
const LANE: egui::Vec2 = vec2(236.0, 40.0);
/// The room of a lane's name.
const NAME: f32 = 56.0;
/// The room of a value's digits.
const DIGITS: f32 = 58.0;
/// The room of a bar that sets a value.
const BAR: f32 = 190.0;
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
}

/// The Meter panel of one dongle.
struct MeterPanel {
    device: DevicePanel<Meter>,
}

impl MeterPanel {
    fn new(api: Api, place: Place) -> Self {
        Self { device: DevicePanel::new(api, place) }
    }

    /// Sends `ask` to the dongle.
    fn send(&mut self, ask: Ask) {
        match ask {
            Ask::Reset => self.device.send(RESET, |device| async move {
                device.call::<_, ()>("meter.reset_totals", &()).await?;
                Ok("The totals start at zero.".to_owned())
            }),
            Ask::Window(window) => self.device.send(WINDOW, |device| async move {
                device.write::<_, MeterError>("meter.window", &window).await.map_err(words::told)?;
                Ok::<_, Failed>(format!("One value is averaged over {}.", Number::secs(Some(window.to_f64()))))
            }),
            Ask::Deadband(deadband) => self.device.send(DEADBAND, |device| async move {
                device.write::<_, MeterError>("meter.deadband", &deadband).await.map_err(words::told)?;
                Ok::<_, Failed>("The timeline marks moves larger than that.".to_owned())
            }),
        }
    }
}

impl RolePanel for MeterPanel {
    fn ui(&mut self, ui: &mut Ui) {
        self.device.poll(ui.ctx());
        for ask in draw(ui, &self.device) {
            self.send(ask);
        }
        sw_panels::outcome(ui, self.device.last());
    }

    fn stats(&self) -> Vec<(String, String)> {
        let reading = self.device.model().reading.as_ref();
        let amps = Number::amps(reading.map(|reading| reading.current.to_f64()));
        vec![("current".to_owned(), amps.to_string())]
    }
}

/// Draws the panel and gives back what was asked for.
fn draw(ui: &mut Ui, device: &DevicePanel<Meter>) -> Vec<Ask> {
    let mut asks = Vec::new();
    device.card("Meter").show(ui, |ui| {
        block(ui, |ui| lanes(ui, device));
        totals(ui, device, &mut asks);
        window(ui, device, &mut asks);
        deadband(ui, device, &mut asks);
    });
    asks
}

/// Current, VBUS in and power, each its value and its last seconds.
fn lanes(ui: &mut Ui, device: &DevicePanel<Meter>) {
    let meter = device.model();
    let reading = meter.reading.as_ref();
    let amps = reading.map(|reading| reading.current.to_f64());
    let has_back_flow = amps.is_some_and(|amps| amps < 0.0);
    let about = "Current to the device, over the last 8 s. It is negative when the device feeds the computer.";
    let current = Value::new("current", about, Number::amps(amps)).big();
    lane(ui, (current, Kind::Current), &meter.trace.current(), device.state());
    if has_back_flow {
        ui.label("The device feeds the computer.");
    }
    let about = "On the computer side of the switch, so it is measured with the plug off too.";
    let volts = Number::volts(reading.map(|reading| reading.vbus_in.to_f64()));
    lane(ui, (Value::new("VBUS in", about, volts), Kind::Voltage), &meter.trace.vbus_in(), device.state());
    let watts = Number::watts(meter.power().map(|power| power.to_f64()));
    let power = Value::new("power", "VBUS in times the current.", watts);
    lane(ui, (power, Kind::Power), &meter.trace.power(), device.state());
}

/// One value with its trace. A lane starts at zero, so a value below it is drawn by its size.
fn lane(ui: &mut Ui, (value, kind): (Value<'_>, Kind), trace: &[f32], state: State) {
    let sizes: Vec<f32> = trace.iter().map(|sample| sample.abs()).collect();
    let top = 1.2 * sizes.iter().copied().fold(0.0, f32::max);
    let (name, about) = kind_words(kind);
    row_with(ui, name, NAME, |ui| {
        ui.add(value.digits_width(DIGITS).state(state.clone()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(Lane::new(name, about).trace(kind, &sizes, top.max(f32::MIN_POSITIVE)).size(LANE).state(state));
        });
    });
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
            ui.columns(names.len(), |columns| {
                for ((ui, name), value) in columns.iter_mut().zip(names).zip(values) {
                    ui.weak(name);
                    ui.add(value.state(device.state()));
                }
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
    let secs = time.to_f64() as u64;
    format!("{:02}:{:02}:{:02}", secs / 3_600, secs / 60 % 60, secs % 60)
}

/// Over how long one value is averaged.
fn window(ui: &mut Ui, device: &DevicePanel<Meter>, asks: &mut Vec<Ask>) {
    let secs = device.model().window.map(|window| window.to_f64());
    let about = "Longer is calmer, shorter shows short peaks. The totals do not depend on it.";
    Section::new(sign::CYCLE, "Averaging window").show(ui, |ui| {
        row(ui, "one value", |ui| {
            let state = known(device, WINDOW);
            let bar = LimitBar::new("Averaging window", about, Kind::Level, WINDOW_SECS).limit(secs);
            let asked = bar.written(|secs| Number::secs(Some(secs))).width(BAR).state(state.clone()).show(ui);
            ui.add(Value::new("Averaging window", about, Number::secs(secs)).state(state));
            asks.extend(asked.wanted.map(|secs| Ask::Window(Second::base(secs as f32))));
        });
    });
}

/// How far a value must move to be marked.
fn deadband(ui: &mut Ui, device: &DevicePanel<Meter>, asks: &mut Vec<Ask>) {
    let deadband = device.model().deadband.as_ref();
    let state = known(device, DEADBAND);
    let volts = |volts| Number::of(volts, &VoltUnit::EXPR, Prefix::Milli, 0);
    let amps = |amps| Number::of(amps, &AmpereUnit::EXPR, Prefix::Milli, 0);
    let about = "Only the marks on the timeline get fewer. The totals count everything.";
    Section::new(sign::LOG, "Mark a new value when it moves by").show(ui, |ui| {
        let voltage = deadband.map(|deadband| deadband.voltage.to_f64());
        let current = deadband.map(|deadband| deadband.current.to_f64());
        let moved = |ui: &mut Ui, name, kind, (top, now): (f64, Option<f64>), written: fn(Option<f64>) -> Number| {
            row(ui, name, |ui| {
                let bar = LimitBar::new(name, about, kind, 0.0..=top).limit(now).width(BAR).state(state.clone());
                let asked = bar.written(|value| written(Some(value))).show(ui);
                ui.add(Value::new(name, about, written(now)).state(state.clone()));
                asked.wanted
            })
        };
        let wanted_volts = moved(ui, "voltage", Kind::Voltage, (DEADBAND_TOPS.0, voltage), volts);
        let wanted_amps = moved(ui, "current", Kind::Current, (DEADBAND_TOPS.1, current), amps);
        // the two are one property: the one not moved is sent as it is
        let Some(known) = deadband else { return };
        asks.extend(wanted_volts.map(|volts| Ask::Deadband(MeterDeadband { voltage: Volt::base(volts as f32), current: known.current })));
        asks.extend(wanted_amps.map(|amps| Ask::Deadband(MeterDeadband { voltage: known.voltage, current: Ampere::base(amps as f32) })));
    });
}

/// The state of the control of the property `name`: disabled with the reason on a firmware without it.
fn known(device: &DevicePanel<Meter>, name: &str) -> State {
    match device.missing(name) {
        Some(why) => State::not_now(why),
        None => device.state_of(name),
    }
}
