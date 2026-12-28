//! The Settings panel: what the dongle does at power-on, and what else it keeps over a power cycle (DEV-3).

use core::ops::RangeInclusive;
use egui::Ui;
use exact_units::units::{Ampere as AmpereUnit, Volt as VoltUnit};
use exact_units::{Prefix, Unit as _};
use portwright_api::{ButtonAction, MeterDeadband, MeterError, PowerError, VbusMode, VioError};
use sw_device_panels::{DevicePanel, DeviceView};
use sw_panels::Failed;
use sw_portwright::send::{self, NotSendable};
use sw_portwright::settings::{self, PowerOn, Settings, UartConfig, UartTextError};
use sw_portwright::words;
use sw_tree::typed::Device;
use ve_device::{Choice, Kind, LimitBar, Number, PanelButton, Section, State, TextEntry, Value, WordSwitch, row, sign};
use ve_theme::Tip;
use ww_si::{Ampere, Second, Volt};

sw_device_panels::role_panel! {
    kind: "portwright-settings",
    title: "Settings",
    about: "What the dongle does at its start, kept over a power cycle.",
    traits: [("portwright_api", "Settings")],
    view: SettingsView,
}

/// The requests that are no setting of their own, by the names their controls ask after. The others go by the name of
/// their setting.
const DEFAULTS: &str = "device.settings.reset";
const GUARD: &str = "device.settings.uart_plug.guard";
const METER: &str = "device.settings.meter";

/// The room of a bar that sets a value.
const BAR: f32 = 160.0;
/// The room of the value after a bar.
const SET: f32 = 62.0 + crate::UNIT;

/// What plug VBUS can do at power-on, without the limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    Off,
    On,
    Auto,
}

impl Start {
    /// What `mode` does; none for a mode of a newer firmware.
    fn of(mode: &VbusMode) -> Option<Self> {
        match mode {
            VbusMode::ForceOff => Some(Self::Off),
            VbusMode::ForceOn { .. } => Some(Self::On),
            VbusMode::Auto { .. } => Some(Self::Auto),
            VbusMode::Unknown(_) => None,
        }
    }

    /// The mode that does this, with the limits `kept` has.
    fn mode(self, kept: &PowerOn) -> Result<VbusMode, NotSendable> {
        match self {
            Self::Off => Ok(VbusMode::ForceOff),
            Self::On => kept.vbus_on(),
            Self::Auto => kept.vbus_auto(),
        }
    }
}

/// The starts of plug VBUS: the word on the control and what it means.
const STARTS: [(Start, &str, &str); 3] = [
    (Start::Off, "off", "The device waits for a click or a script."),
    (Start::On, "on", "On at once, with the voltage limit."),
    (
        Start::Auto,
        "auto",
        "On at once, up to 2 A and the voltage limit kept here, or 5.5 V when none is kept.",
    ),
];

/// What a press of the button can do: the word on the control and what it means.
const ACTIONS: [(ButtonAction, &str, &str); 4] = [
    (ButtonAction::Off, "nothing", "A press is only recorded."),
    (ButtonAction::ToggleVbus, "VBUS", "Switches plug VBUS off and on."),
    (ButtonAction::CycleVbus, "cycle", "Cuts plug VBUS for 500 ms."),
    (ButtonAction::ToggleData, "data", "Switches the USB data lines off and on."),
];

/// What the person asked for.
#[derive(Debug, Clone, PartialEq)]
enum Ask {
    /// Every setting as it left the factory.
    Defaults,
    /// Plug VBUS from the next start on.
    PlugVbus(VbusMode),
    /// VIO from the next start on.
    Vio(Volt),
    /// What a press of the button does.
    Button(ButtonAction),
    /// The speed and format of the plug's UART, as typed.
    Uart(String),
    /// The guard of the plug's UART, on or off.
    Guard(bool),
    /// What the meter is set to now, kept.
    Meter,
    /// The current the hardware cuts at.
    CutCurrent(Ampere),
    /// How far plug VBUS may be above the computer's.
    ReverseMargin(Volt),
    /// A value for this request that the dongle cannot read: nothing is sent.
    Refused(&'static str, NotSendable),
}

/// The Settings panel; the text being typed is the entry's own.
#[derive(Default)]
struct SettingsView;

impl DeviceView for SettingsView {
    type Model = Settings;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Settings>) -> Vec<Ask> {
        let mut asks = Vec::new();
        device.card(ui).show(ui, |ui| {
            at_power_on(ui, device, &mut asks);
            kept(ui, device, &mut asks);
        });
        asks
    }

    fn send(device: &mut DevicePanel<Settings>, ask: Ask) {
        match ask {
            Ask::Refused(request, why) => device.refuse(request, &why),
            Ask::Defaults => device.send(DEFAULTS, reset),
            Ask::PlugVbus(mode) => device.send(settings::PLUG_VBUS, |device| keep_plug_vbus(device, mode)),
            Ask::Vio(level) => device.send(settings::VIO, |device| keep_vio(device, level)),
            Ask::Button(action) => device.send(settings::BUTTON, |device| keep_button(device, action)),
            Ask::Uart(typed) => device.send(settings::UART, |device| keep_uart(device, move |config| settings::uart_from(&config, &typed))),
            Ask::Guard(on) => {
                device.send(GUARD, |device| keep_uart(device, move |config| Ok(UartConfig { prevent_back_feed: on, ..config })));
            }
            Ask::Meter => device.send(METER, keep_meter),
            Ask::CutCurrent(current) => device.send(settings::CUT_CURRENT, |device| keep_cut_current(device, current)),
            Ask::ReverseMargin(margin) => {
                device.send(settings::REVERSE_MARGIN, |device| keep_reverse_margin(device, margin));
            }
        }
    }

    fn stats(settings: &Settings) -> Vec<(String, String)> {
        let start = settings.power_on.plug_vbus.as_ref().and_then(Start::of);
        let known = STARTS.iter().find(|(known, ..)| Some(*known) == start);
        let word = known.map_or("\u{2013}", |(_, word, _)| *word);
        vec![("VBUS at power-on".to_owned(), word.to_owned())]
    }
}

async fn reset(device: Device) -> Result<String, Failed> {
    device.call::<_, ()>(DEFAULTS, &()).await?;
    Ok("Every setting is back as it left the factory, the name and notes too.".to_owned())
}

async fn keep_plug_vbus(device: Device, mode: VbusMode) -> Result<String, Failed> {
    device.write::<_, PowerError>(settings::PLUG_VBUS, &mode).await.map_err(words::told)?;
    let done = match mode {
        VbusMode::ForceOff => "From the next start on, plug VBUS stays off.",
        _ => "From the next start on, plug VBUS is on at once.",
    };
    Ok(done.to_owned())
}

async fn keep_vio(device: Device, level: Volt) -> Result<String, Failed> {
    device.write::<_, VioError>(settings::VIO, &level).await.map_err(words::told)?;
    Ok(format!("From the next start on, VIO is {}.", vio_level(Some(level.to_f64()))))
}

async fn keep_button(device: Device, action: ButtonAction) -> Result<String, Failed> {
    device.set(settings::BUTTON, &action).await?;
    Ok("The button does this from now on.".to_owned())
}

/// Keeps the plug's UART as `change` makes it. The speed and the guard are one setting, so the part not asked for is
/// read from the dongle first: a script may have changed it since the panel last read it.
async fn keep_uart<F>(device: Device, change: F) -> Result<String, Failed>
where
    F: FnOnce(UartConfig) -> Result<UartConfig, UartTextError>,
{
    let config = change(device.read(settings::UART).await?).map_err(|error| Failed::new(error.to_string()))?;
    device.set(settings::UART, &config).await?;
    let guard = if config.prevent_back_feed { "on" } else { "off" };
    Ok(format!("The plug's UART starts with {}, the guard {guard}.", settings::uart_text(&config)))
}

/// Keeps what the meter is set to at this moment: the dongle itself keeps nothing of what the Meter panel sets.
async fn keep_meter(device: Device) -> Result<String, Failed> {
    let window: Second = device.read("meter.window").await?;
    let deadband: MeterDeadband = device.read("meter.deadband").await?;
    let unsendable = |why: NotSendable| Failed::new(why.to_string());
    let window = send::secs(window).map_err(unsendable)?;
    let deadband = MeterDeadband {
        voltage: send::volts(deadband.voltage).map_err(unsendable)?,
        current: send::amps(deadband.current).map_err(unsendable)?,
    };
    device.write::<_, MeterError>(settings::METER_WINDOW, &window).await.map_err(words::told)?;
    device.write::<_, MeterError>(settings::METER_DEADBAND, &deadband).await.map_err(words::told)?;
    Ok(format!("The meter starts with {}.", meter_text(window, &deadband)))
}

async fn keep_cut_current(device: Device, current: Ampere) -> Result<String, Failed> {
    device.write::<_, PowerError>(settings::CUT_CURRENT, &current).await.map_err(words::told)?;
    Ok(format!("The hardware cuts plug VBUS above {}.", amps(Some(current.to_f64()))))
}

async fn keep_reverse_margin(device: Device, margin: Volt) -> Result<String, Failed> {
    device.write::<_, PowerError>(settings::REVERSE_MARGIN, &margin).await.map_err(words::told)?;
    Ok(format!("Plug VBUS may be {} above the computer's.", volts(Some(margin.to_f64()))))
}

/// What applies at the next start only: plug VBUS and VIO.
fn at_power_on(ui: &mut Ui, device: &DevicePanel<Settings>, asks: &mut Vec<Ask>) {
    let about = "Puts every setting back as it left the factory. Its name and notes go too, the calibration stays.";
    let defaults = PanelButton::new("Defaults", about).state(device.state_of(DEFAULTS));
    let (defaults, ()) = Section::new(sign::POWER, "At power-on").fact("from the next start on").show_with(
        ui,
        |ui| ui.add(defaults),
        |ui| {
            plug_vbus(ui, device, asks);
            vio(ui, device, asks);
        },
    );
    asks.extend(defaults.clicked().then_some(Ask::Defaults));
}

/// What stands beside the choice of `mode`, its limits, and what they do.
fn mode_note(mode: &VbusMode) -> (String, String) {
    match mode {
        VbusMode::ForceOff => ("the safe choice".to_owned(), "A device on the plug gets no power unasked.".to_owned()),
        VbusMode::ForceOn { max_voltage } => {
            let about = "Plug VBUS goes off when its voltage is above this.";
            (format!("≤ {}", volts(Some(max_voltage.to_f64()))), about.to_owned())
        }
        VbusMode::Auto { max_voltage, max_current, max_power, .. } => (
            format!("≤ {}, {}", volts(Some(max_voltage.to_f64())), amps(Some(max_current.to_f64()))),
            format!("Plug VBUS goes off above these, and above {:.1} W.", max_power.to_f64()),
        ),
        VbusMode::Unknown(_) => ("a newer mode".to_owned(), "This version of the app does not know it.".to_owned()),
    }
}

fn plug_vbus(ui: &mut Ui, device: &DevicePanel<Settings>, asks: &mut Vec<Ask>) {
    let kept = &device.model().power_on;
    let mode = kept.plug_vbus.as_ref();
    let start = mode.and_then(Start::of);
    let picked = start.and_then(|start| STARTS.iter().position(|(known, ..)| *known == start));
    row(ui, "plug VBUS", |ui| {
        let about = "What plug VBUS does when the dongle gets power. It changes nothing now.";
        let mut choice = Choice::new("Plug VBUS at power-on", about, picked);
        for (_, word, about) in STARTS {
            choice = choice.item(word, about);
        }
        let asked = choice.width(150.0).state(device.known(settings::PLUG_VBUS)).show(ui);
        if let Some((note, about)) = mode.map(mode_note) {
            Tip::new("Plug VBUS").text(about).show(ui.weak(note));
        }
        let wanted = asked.wanted.and_then(|wanted| STARTS.get(wanted));
        asks.extend(wanted.map(|(start, ..)| start.mode(kept).map_or_else(|why| Ask::Refused(settings::PLUG_VBUS, why), Ask::PlugVbus)));
    });
}

fn vio(ui: &mut Ui, device: &DevicePanel<Settings>, asks: &mut Vec<Ask>) {
    let kept = &device.model().power_on;
    let bar = Bar {
        name: "VIO at power-on",
        about: "The level of the signals when the dongle gets power: off, or 1.2 to 3.3 V. It changes nothing now.",
        kind: Kind::Level,
        range: ends(&settings::VIO_LEVELS, Volt::to_f64),
        now: kept.vio.map(|level| level.to_f64()),
        written: vio_level,
    };
    let wanted = row(ui, "VIO", |ui| bar.show(ui, device.known(settings::VIO)));
    asks.extend(wanted.map(|wanted| {
        send::volts(Volt::base(in_hundredths(wanted)))
            .map_or_else(|why| Ask::Refused(settings::VIO, why), |level| Ask::Vio(kept.vio_for(level)))
    }));
}

/// The settings that need no new start.
fn kept(ui: &mut Ui, device: &DevicePanel<Settings>, asks: &mut Vec<Ask>) {
    Section::new(sign::GEAR, "Kept").fact("over a power cycle").show(ui, |ui| {
        button(ui, device, asks);
        uart(ui, device, asks);
        meter(ui, device, asks);
        limits(ui, device, asks);
    });
}

fn button(ui: &mut Ui, device: &DevicePanel<Settings>, asks: &mut Vec<Ask>) {
    let action = device.model().button_action;
    let picked = action.and_then(|action| ACTIONS.iter().position(|(known, ..)| *known == action));
    row(ui, "button", |ui| {
        let mut choice = Choice::new("A press of the button", "What a press of the dongle's button does.", picked);
        for (_, word, about) in ACTIONS {
            choice = choice.item(word, about);
        }
        let asked = choice.width(226.0).state(device.known(settings::BUTTON)).show(ui);
        let wanted = asked.wanted.and_then(|wanted| ACTIONS.get(wanted));
        asks.extend(wanted.map(|(action, ..)| Ask::Button(*action)));
    });
    if matches!(action, Some(ButtonAction::Unknown(_))) {
        ui.weak("The button does something this version of the app does not know.");
    }
}

fn uart(ui: &mut Ui, device: &DevicePanel<Settings>, asks: &mut Vec<Ask>) {
    let config = device.model().uart_plug.as_ref();
    row(ui, "plug UART", |ui| {
        let text = config.map(settings::uart_text).unwrap_or_default();
        let about = "The speed and the format it starts with: data bits, parity, stop bits.";
        let entry = TextEntry::new("Plug UART", about, &text).width(110.0);
        let typed = entry.state(uart_state(device, settings::UART)).show(ui).wanted;
        let about = "Holds TX low while the device has no power, so the pin does not feed it.";
        let guard = WordSwitch::new("Back-feed guard", about, config.map(|config| config.prevent_back_feed));
        let guard = guard.words("back-feed guard", "no guard").width(130.0);
        let switched = guard.state(uart_state(device, GUARD)).show(ui).wanted;
        asks.extend(typed.map(Ask::Uart));
        asks.extend(switched.map(Ask::Guard));
    });
}

/// The state of the part of the UART's row that sends `request`. Both write the whole setting, so while one is on its
/// way the other waits too.
fn uart_state(device: &DevicePanel<Settings>, request: &str) -> State {
    if [settings::UART, GUARD].iter().any(|part| device.is_waiting(part)) {
        State::busy("asked")
    } else {
        device.known_as(settings::UART, request)
    }
}

fn meter(ui: &mut Ui, device: &DevicePanel<Settings>, asks: &mut Vec<Ask>) {
    let start = &device.model().meter;
    let now = start.window.zip(start.deadband.as_ref());
    row(ui, "meter", |ui| {
        let about = "The averaging window and the smallest moves the meter starts with.";
        let text = Number::text(now.map(|(window, deadband)| meter_text(window, deadband)), "");
        ui.add(Value::new("Meter at power-on", about, text).state(device.state()));
    });
    row(ui, "", |ui| {
        let state = device.known_as(settings::METER_WINDOW, METER);
        let about = "Keeps what the Meter panel is set to now. Without it, a change there is lost with the power.";
        let copy = ui.add(PanelButton::new("Copy Meter", about).state(state));
        asks.extend(copy.clicked().then_some(Ask::Meter));
    });
}

/// The two limits that hold in every mode of plug VBUS.
fn limits(ui: &mut Ui, device: &DevicePanel<Settings>, asks: &mut Vec<Ask>) {
    let limits = &device.model().limits;
    let cut = Bar {
        name: "Cut current",
        about: "Above it the hardware cuts plug VBUS within 16 µs, in any mode. It applies at once.",
        kind: Kind::Current,
        range: ends(&settings::CUT_CURRENTS, Ampere::to_f64),
        now: limits.cut_current.map(|current| current.to_f64()),
        written: amps,
    };
    let wanted = row(ui, "cut above", |ui| cut.show(ui, device.known(settings::CUT_CURRENT)));
    asks.extend(wanted.map(|wanted| {
        send::amps(Ampere::base(in_hundredths(wanted))).map_or_else(|why| Ask::Refused(settings::CUT_CURRENT, why), Ask::CutCurrent)
    }));
    let margin = Bar {
        name: "Back-flow margin",
        about: "Plug VBUS goes off this far above the computer's, so the device does not feed it. It applies at once.",
        kind: Kind::Voltage,
        range: ends(&settings::REVERSE_MARGINS, Volt::to_f64),
        now: limits.reverse_margin.map(|margin| margin.to_f64()),
        written: volts,
    };
    let wanted = row(ui, "back flow", |ui| margin.show(ui, device.known(settings::REVERSE_MARGIN)));
    asks.extend(wanted.map(|wanted| {
        send::volts(Volt::base(in_hundredths(wanted))).map_or_else(|why| Ask::Refused(settings::REVERSE_MARGIN, why), Ask::ReverseMargin)
    }));
}

/// A value set on a bar, with its number beside it.
struct Bar {
    name: &'static str,
    about: &'static str,
    kind: Kind,
    range: RangeInclusive<f64>,
    now: Option<f64>,
    written: fn(Option<f64>) -> Number,
}

impl Bar {
    /// Draws it; gives back the value asked for.
    fn show(self, ui: &mut Ui, state: State) -> Option<f64> {
        let written = self.written;
        let bar = LimitBar::new(self.name, self.about, self.kind, self.range)
            .limit(self.now)
            .width(crate::rest(ui, BAR, SET));
        let asked = bar.written(move |value| written(Some(value))).state(state.clone()).show(ui);
        ui.add(Value::new(self.name, self.about, written(self.now)).state(state));
        asked.wanted
    }
}

/// The ends of `range` as a bar takes them.
fn ends<Q>(range: &RangeInclusive<Q>, plain: fn(&Q) -> f64) -> RangeInclusive<f64> {
    plain(range.start())..=plain(range.end())
}

/// `wanted` to the two decimals the panel shows.
fn in_hundredths(wanted: f64) -> f64 {
    (wanted * 100.0).round() / 100.0
}

fn volts(value: Option<f64>) -> Number {
    Number::of(value, VoltUnit::EXPR, Prefix::Unit, 2)
}

fn amps(value: Option<f64>) -> Number {
    Number::of(value, AmpereUnit::EXPR, Prefix::Unit, 2)
}

/// A level of VIO, where 0 V is off.
fn vio_level(value: Option<f64>) -> Number {
    match value {
        Some(level) if level <= 0.0 => Number::text(Some("off"), ""),
        value => volts(value),
    }
}

/// How the meter averages and marks: `10.0 ms ± 20 mV ± 10 mA`.
fn meter_text(window: Second, deadband: &MeterDeadband) -> String {
    let window = Number::secs(Some(window.to_f64()));
    let voltage = Number::of(Some(deadband.voltage.to_f64()), VoltUnit::EXPR, Prefix::Milli, 0);
    let current = Number::of(Some(deadband.current.to_f64()), AmpereUnit::EXPR, Prefix::Milli, 0);
    format!("{window} ± {voltage} ± {current}")
}
