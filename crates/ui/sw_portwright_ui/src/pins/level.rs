//! VIO, the signal level of the SBU pins and of H1 to H3.

use super::{Ask, DETECT, VIO, written};
use egui::Ui;
use portwright_api::VioRange;
use sw_panels::DevicePanel;
use sw_portwright::pins::{Pins, found};
use sw_portwright::{send, words};
use ve_device::{Choice, Kind, LimitBar, Live, PanelButton, Section, State, Value, row, sign};
use ww_si::Volt;

/// What VIO is, for its tooltips.
const ABOUT: &str = "High level of the SBU pins and of H1 to H3. Set it to the level of the device before a session starts.";
/// The room of the bar that sets it.
const BAR: f32 = 170.0;
/// How near a level is to a usual one to count as it, in volts: the dongle rounds to its own steps.
const NEAR: f64 = 0.01;

/// The usual levels, by the names of their choices.
fn usual() -> [(&'static str, Volt); 5] {
    [
        ("off", Volt::milli(0)),
        ("1.2", Volt::milli(1_200)),
        ("1.8", Volt::milli(1_800)),
        ("2.5", Volt::milli(2_500)),
        ("3.3", Volt::milli(3_300)),
    ]
}

/// The level, the usual ones, and the measurement of the target's.
pub(super) fn vio(ui: &mut Ui, device: &DevicePanel<Pins>, asks: &mut Vec<Ask>) {
    let pins = device.model();
    let state = level_state(device);
    Section::new(sign::POWER, "VIO, the signal level").show(ui, |ui| {
        asks.extend(row(ui, "level", |ui| bar(ui, pins, state.clone())));
        asks.extend(row(ui, "usual", |ui| choice(ui, pins, state)));
        asks.extend(row(ui, "target", |ui| detect(ui, device)));
        if let Some(target) = pins.target.as_ref() {
            ui.weak(found(target));
        }
    });
}

/// The state of the controls that set VIO. A level that cannot be read is trouble: the next one set may end it.
fn level_state(device: &DevicePanel<Pins>) -> State {
    match (device.held(VIO, fixed(device.model())), device.missing(VIO)) {
        (State::Ready, Some(why)) => State::trouble("off", why),
        (state, _) => state,
    }
}

/// Why nothing changes VIO on a board that makes one level only.
fn fixed(pins: &Pins) -> Option<String> {
    let range = pins.vio_range.as_ref().filter(|range| range.min == range.max)?;
    Some(format!("VIO is fixed at {} on this board.", written(Some(range.max.to_f64()))))
}

/// VIO on the range of the board.
fn bar(ui: &mut Ui, pins: &Pins, state: State) -> Option<Ask> {
    let now = pins.vio.as_ref().map(|level| level.to_f64());
    // before the range is read the bar is empty and takes no input
    let scale = pins.vio_range.as_ref().map_or(0.0..=1.0, |range| range.min.to_f64()..=range.max.to_f64());
    let live = Live { now, ..Live::default() };
    let bar = LimitBar::new("VIO", ABOUT, Kind::Level, scale).live(live).limit(now);
    let asked = bar.written(|volts| written(Some(volts))).width(BAR).link("vio").state(state.clone()).show(ui);
    let shown = asked.held.or(now);
    // a level that cannot be changed is still a live value
    let state = if matches!(state, State::NotNow(_)) { State::Ready } else { state };
    ui.add(Value::new("VIO level", ABOUT, written(shown)).link("vio").state(state));
    asked
        .wanted
        .map(|volts| send::volts(Volt::base(volts)).map_or_else(|why| Ask::Refused(VIO, why), Ask::Vio))
}

/// The usual levels to pick from.
fn choice(ui: &mut Ui, pins: &Pins, state: State) -> Option<Ask> {
    let levels = usual();
    let is_near = |a: &Volt, b: &Volt| (a.to_f64() - b.to_f64()).abs() < NEAR;
    let picked = pins.vio.as_ref().and_then(|now| levels.iter().position(|(_, level)| is_near(now, level)));
    let choice = Choice::new("Usual levels", ABOUT, picked).state(state);
    let choice = levels.iter().fold(choice, |choice, (name, level)| match &pins.vio_range {
        Some(range) if *name != "off" && !takes(range, level) => choice.item_off(name, "This board does not make this level."),
        _ if *name == "off" => choice.item(name, "The pins drive nothing until a level is set."),
        _ => choice.item(name, "Volts. It applies at once to everything on these pins."),
    });
    let (_, level) = levels.get(choice.show(ui).wanted?)?;
    Some(Ask::Vio(*level))
}

/// Whether a board of `range` makes `level`.
fn takes(range: &VioRange, level: &Volt) -> bool {
    (range.min.to_f64() - NEAR..=range.max.to_f64() + NEAR).contains(&level.to_f64())
}

/// Measures the target's level and takes it.
fn detect(ui: &mut Ui, device: &DevicePanel<Pins>) -> Option<Ask> {
    let pins = device.model();
    let held = pins.sbu_holder().map(|holder| format!("{}. Let go first.", words::held(&holder)));
    let hold = fixed(pins).or_else(|| device.missing("vio.target").map(str::to_owned)).or(held);
    let about = "Measures the level the device holds the SBU pins at and sets VIO to it. It takes up to 1 s; VIO goes to \
        3.3 V meanwhile, and the pull-ups go off.";
    let button = PanelButton::new("Find the level", about).state(device.held(DETECT, hold));
    ui.add(button).clicked().then_some(Ask::Detect)
}
