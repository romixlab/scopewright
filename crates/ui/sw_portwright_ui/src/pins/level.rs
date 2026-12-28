//! VIO, the signal level of the SBU pins and of H1 to H3.

use super::{Ask, DETECT, VIO, written};
use egui::{Align2, FontId, Rect, Sense, Ui, pos2, vec2};
use portwright_api::VioRange;
use std::ops::RangeInclusive;
use sw_device_panels::DevicePanel;
use sw_portwright::pins::{Pins, found};
use sw_portwright::{send, words};
use ve_device::{Choice, Kind, LimitBar, Live, PanelButton, Section, State, Value, row, sign};
use ve_theme::Tokens;
use ww_si::Volt;

/// What VIO is, for its tooltips.
const ABOUT: &str = "High level of the SBU pins and of H1 to H3. Set it to the level of the device before a session starts.";
/// The room of the bar that sets it.
const BAR: f32 = 160.0;
/// The room of the value after the bar.
const SET: f32 = 62.0 + crate::UNIT;
/// How near a level is to a usual one to count as it, in volts: the dongle rounds to its own steps.
const NEAR: f64 = 0.01;
/// How near to a usual level the mark stops at it, in volts: less than one step of an arrow key, which must get away.
const STOP: f64 = 0.05;
/// The room of the ticks' words under the bar, points.
const WORDS_ROOM: f32 = 14.0;
/// How long a tick is, points.
const TICK: f32 = 5.0;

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
        asks.extend(bar(ui, pins, state.clone()));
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

/// VIO on a bar from 0 V, where the mark stands while it is off, with ticks at the usual levels.
fn bar(ui: &mut Ui, pins: &Pins, state: State) -> Option<Ask> {
    let now = pins.vio.as_ref().map(|level| level.to_f64());
    let taken = |place: f64| pins.vio_range.as_ref().map_or(place, |range| nearest(range, now, place));
    let live = Live { now, ..Live::default() };
    let bar = LimitBar::new("VIO", ABOUT, Kind::Level, scale(pins)).live(live).limit(now);
    let bar = bar.written(|volts| written(Some(volts))).link("vio").state(state.clone());
    let asked = row(ui, "level", |ui| {
        let asked = bar.width(crate::rest(ui, BAR, SET)).show(ui);
        let shown = asked.held.map(taken).or(now);
        // a level that cannot be changed is still a live value
        let state = if matches!(state, State::NotNow(_)) { State::Ready } else { state };
        ui.add(Value::new("VIO level", ABOUT, written(shown)).link("vio").state(state));
        asked
    });
    ticks(ui, pins, asked.response.rect);
    asked
        .wanted
        .map(|place| send::volts(Volt::base(taken(place))).map_or_else(|why| Ask::Refused(VIO, why), Ask::Vio))
}

/// The bar's ends. Before the range is read the bar is empty and takes no input.
fn scale(pins: &Pins) -> RangeInclusive<f64> {
    0.0..=pins.vio_range.as_ref().map_or(1.0, |range| range.max.to_f64())
}

/// The level a board of `range` is asked for when the mark is let go at `place`: a usual one close by, else the place
/// itself. Between 0 V and the lowest level there is nothing: a mark that comes from off goes to the lowest, one that
/// comes from a level goes to the nearer end.
fn nearest(range: &VioRange, now: Option<f64>, place: f64) -> f64 {
    let (min, max) = (range.min.to_f64(), range.max.to_f64());
    let is_off = now.is_none_or(|now| now < NEAR);
    let off_below = if is_off { STOP } else { min / 2.0 };
    if place < off_below {
        return 0.0;
    }
    let levels = usual().into_iter().filter(|(_, level)| takes(range, level));
    let mut stops = levels.map(|(_, level)| level.to_f64());
    stops.find(|stop| (stop - place).abs() < STOP).unwrap_or(place.clamp(min, max))
}

/// The usual levels this board makes, as ticks under the bar at `bar`.
fn ticks(ui: &mut Ui, pins: &Pins, bar: Rect) {
    let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), WORDS_ROOM), Sense::hover());
    let Some(range) = &pins.vio_range else { return };
    let tokens = Tokens::of_ui(ui);
    let (ink, words) = (tokens.colors.text_muted, FontId::monospace(tokens.type_scale.small.size));
    let end = range.max.to_f64();
    for (name, level) in usual().iter().filter(|(_, level)| takes(range, level)) {
        let x = bar.left() + bar.width() * (level.to_f64() / end) as f32;
        ui.painter().vline(x, bar.bottom() - TICK..=bar.bottom(), (1.0, ink));
        ui.painter().text(pos2(x, strip.top()), Align2::CENTER_TOP, name, words.clone(), ink);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> VioRange {
        VioRange { min: Volt::milli(1_200), max: Volt::milli(3_300) }
    }

    fn asked(now: f64, place: f64) -> Volt {
        send::volts(Volt::base(nearest(&board(), Some(now), place))).expect("the board makes it")
    }

    #[test]
    fn the_bar_has_a_place_for_off() {
        let pins = Pins {
            vio: Some(Volt::milli(0)),
            vio_range: Some(board()),
            ..Pins::default()
        };
        assert_eq!(scale(&pins), 0.0..=3.3);
    }

    #[test]
    fn the_mark_never_asks_for_a_level_the_board_does_not_make() {
        assert_eq!(asked(0.0, 0.02), Volt::milli(0), "a click on the mark at off");
        assert_eq!(asked(0.0, 0.066), Volt::milli(1_200), "one step up from off");
        assert_eq!(asked(1.8, 0.9), Volt::milli(1_200));
        assert_eq!(asked(1.8, 0.4), Volt::milli(0));
    }

    #[test]
    fn the_mark_stops_at_a_usual_level_and_gets_away_from_it() {
        assert_eq!(asked(3.3, 1.83), Volt::milli(1_800));
        assert_eq!(asked(1.8, 1.866), Volt::milli(1_866));
    }
}
