//! The bus drawn as two wires with its pull-ups, its level and the chips that answered; a list in a narrow tile
//! (I2C-4).
//!
//! The levels of the lines are those the bus told with its last answer. While it is off both read low, which says
//! nothing, so they stand as "not known". High alone does not prove a pull-up: the plug holds idle lines up weakly.

use crate::bus::TileBus;
use crate::power::{is_turned_on, no_pullups, pullups_refused, speed_text, switch_pullups, volts};
use crate::state::BusState;
use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, CornerRadius, FontId, Id, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use egui::{WidgetInfo, WidgetType};
use sw_i2c::control::{self, BusAnswer, BusRequest};
use ve_theme::props::{hint, notice};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_i2c::I2cAddress;

/// In a tile narrower than this, in points, the wires are a list.
const WIDE_MIN: f32 = 560.0;
/// The size of the box of a chip, points.
const BOX: Vec2 = vec2(136.0, 58.0);
/// The room of the names and levels of the lines at their left, points.
const NAMES_WIDTH: f32 = 104.0;
/// The room between the two lines, and above the first, points.
const LINES_APART: f32 = 22.0;
/// How far apart the two taps of a chip are, points.
const TAPS_APART: f32 = 16.0;
/// The size of the dot where a tap meets its line, points.
const DOT: f32 = 2.5;

/// What the tile keeps between frames for it.
#[derive(Debug, Default)]
pub(crate) struct Wires {
    /// Whether the pull-ups of a device without pins of its own are on, as it last answered.
    pullups: Option<bool>,
    /// Why a click on the pull-ups was not taken.
    refused: Option<String>,
}

/// What a line is known to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineLevel {
    High,
    Low,
    Unknown,
}

impl LineLevel {
    const fn word(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Low => "low",
            Self::Unknown => "not known",
        }
    }

    fn ink(self, t: &Tokens) -> Color32 {
        match self {
            Self::High => t.colors.text,
            Self::Low => t.colors.crit,
            Self::Unknown => t.colors.text_muted,
        }
    }
}

/// A chip on the wires.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Hung {
    address: u8,
    /// What a person called it; may be empty.
    name: String,
    /// What it may be, or that it did not answer.
    what: String,
    /// Every chip that may sit at its address.
    candidates: Vec<String>,
    /// Whether the last scan found it.
    is_found: bool,
}

impl Hung {
    /// The name its box and its row are found by.
    fn label(&self) -> String {
        format!("On the wires: {:#04x}", self.address)
    }

    fn about(&self) -> String {
        let fits = match self.candidates.as_slice() {
            [] => "No chip the app knows of uses this address.".to_owned(),
            known => format!("At this address sit: {}.", known.join(", ")),
        };
        let state = if self.is_found {
            "It answered the last scan."
        } else {
            "It is in the project's list and did not answer a scan yet."
        };
        format!("{state} {fits} A click picks it, and what it holds shows below.")
    }
}

/// What the level of the lines is, for its tooltip.
const VIO_ABOUT: &str = "VIO, the voltage of a high line, as the dongle tells it.";
/// What the lines tell, for their tooltip.
const LINES_ABOUT: &str = "As the bus told with its last answer. Both are high while nobody talks. High alone does not prove a pull-up: the \
    plug holds idle lines up weakly.";

impl Wires {
    /// Takes the answers of this frame and draws it.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus) {
        self.take(bus);
        let state = bus.state();
        let chips = hung(bus);
        self.head(ui, bus, &state);
        if ui.available_width() < WIDE_MIN {
            list(ui, bus, &state, &chips);
        } else {
            draw(ui, bus, &state, &chips);
        }
        if let Some(why) = &self.refused {
            notice(ui, Tone::Warn, why.clone());
        }
        if chips.is_empty() && is_turned_on(&state) {
            hint(
                ui,
                if bus.found().is_some() {
                    "No chip answered the scan."
                } else {
                    "Not scanned yet."
                },
            );
        }
    }

    /// Takes what a device without pins says of its pull-ups.
    fn take(&mut self, bus: &TileBus) {
        for answered in bus.answers() {
            match (&answered.request, &answered.answer) {
                (BusRequest::SetPullups(is_on), Ok(BusAnswer::Switched)) => self.pullups = Some(*is_on),
                (BusRequest::Pullups, Ok(BusAnswer::Pullups(is_on))) => self.pullups = Some(*is_on),
                _ => {}
            }
        }
    }

    /// The state in words, the level and the pull-ups.
    fn head(&mut self, ui: &mut Ui, bus: &mut TileBus, state: &BusState) {
        let level = bus.pins().map(|(pins, _)| pins.model().vio);
        let pullups = bus.pins().map_or(self.pullups, |(pins, _)| pins.model().pullups);
        let off = pullups_off(bus, state, pullups);
        ui.horizontal_wrapped(|ui| {
            ui.badge(
                state_text(state),
                tone(state),
                "Where the bus stands: whether it is on, at which speed, or what keeps it off.",
            );
            if let Some(level) = level {
                let text = match level {
                    None => "VIO not known".to_owned(),
                    Some(level) if level.to_f64() <= 0.0 => "VIO off".to_owned(),
                    Some(level) => format!("VIO {}", volts(&level)),
                };
                ui.badge(text, Tone::Neutral, VIO_ABOUT);
            }
            let about = "Two resistors of 2.2 kΩ in the dongle, from the lines to VIO. A click switches both. Leave them off when your \
                board has its own, or runs at another voltage.";
            let shown = ui.add(ActionButton::new(pullups_text(pullups), about).disabled_because(off));
            ve_basics::hover_link(ui, "sw_i2c_ui.pullups", &shown);
            if shown.clicked() {
                let switched = switch_pullups(bus, pullups != Some(true));
                self.refused = switched.err().map(|why| format!("The pull-ups were not switched: {why}."));
            }
        });
    }
}

/// The pull-ups in the device, in words.
const fn pullups_text(pullups: Option<bool>) -> &'static str {
    match pullups {
        Some(true) => "Pull-ups on",
        Some(false) => "Pull-ups off",
        None => "Pull-ups not known",
    }
}

/// Why a click cannot switch the pull-ups.
fn pullups_off(bus: &mut TileBus, state: &BusState, pullups: Option<bool>) -> Option<String> {
    if let Some(why) = no_pullups(bus) {
        return Some(why);
    }
    if !is_turned_on(state) {
        let why = state.why_not().unwrap_or_default();
        return Some(format!("{why}. Where the pull-ups are is chosen below"));
    }
    if bus.is_busy() {
        return Some("The bus is at work".to_owned());
    }
    pullups_refused(bus).filter(|_| pullups != Some(true))
}

/// Where the bus stands, in a few words.
fn state_text(state: &BusState) -> String {
    match state {
        BusState::Reading => "not read yet".to_owned(),
        BusState::Away { .. } => "away".to_owned(),
        BusState::Held { .. } => "pins in use".to_owned(),
        BusState::NoLevel => "no level".to_owned(),
        BusState::Off { .. } => "off".to_owned(),
        BusState::Stuck { .. } => "on, held low".to_owned(),
        BusState::On { config } => config
            .as_ref()
            .and_then(control::speed)
            .map_or_else(|| "on, speed not known".to_owned(), |speed| format!("on, {}", speed_text(speed))),
    }
}

const fn tone(state: &BusState) -> Tone {
    match state {
        BusState::On { .. } => Tone::Good,
        BusState::Stuck { .. } => Tone::Crit,
        BusState::Held { .. } | BusState::NoLevel => Tone::Warn,
        BusState::Reading | BusState::Away { .. } | BusState::Off { .. } => Tone::Neutral,
    }
}

/// The levels of SCL and SDA. Those of a bus that is not on are not known, whatever was read.
fn levels(state: &BusState, is_read: bool) -> [LineLevel; 2] {
    let of = |is_low: bool| if is_low { LineLevel::Low } else { LineLevel::High };
    match state {
        BusState::Stuck { scl_low, sda_low } => [of(*scl_low), of(*sda_low)],
        BusState::On { .. } if is_read => [LineLevel::High; 2],
        _ => [LineLevel::Unknown; 2],
    }
}

/// The levels of the lines in words, for the list.
fn levels_text([scl, sda]: [LineLevel; 2]) -> String {
    if scl == LineLevel::Unknown && sda == LineLevel::Unknown {
        return "Levels not known".to_owned();
    }
    format!("SCL {}, SDA {}", scl.word(), sda.word())
}

/// The chips of the bus, by rising address: those the last scan found, and those of the project's list.
fn hung(bus: &mut TileBus) -> Vec<Hung> {
    let seven = |address: &I2cAddress| match address {
        I2cAddress::Seven(address) => Some(address.value()),
        I2cAddress::Ten(_) => None,
    };
    let is_scanned = bus.found().is_some();
    let found: Vec<u8> = bus.found().unwrap_or_default().iter().filter_map(seven).collect();
    let kept = bus
        .file()
        .map(|file| file.chips.iter().map(|chip| (chip.address, chip.name.clone())).collect::<Vec<_>>());
    let kept = kept.unwrap_or_default();
    let mut addresses: Vec<u8> = found.iter().copied().chain(kept.iter().map(|(address, _)| *address)).collect();
    addresses.sort_unstable();
    addresses.dedup();
    let hang = |address: u8| {
        let usual = bus.chips_at(address);
        let is_found = found.contains(&address);
        let candidates = match &usual {
            Some(Ok(chips)) => chips.iter().map(|chip| chip.chip.to_string()).collect(),
            _ => Vec::new(),
        };
        let what = match (is_found, usual) {
            (false, _) if is_scanned => "no answer".to_owned(),
            (false, _) => "not scanned yet".to_owned(),
            (true, None) => "looked up".to_owned(),
            (true, Some(Err(_))) => "not looked up".to_owned(),
            (true, Some(Ok(_))) => may_be(&candidates),
        };
        let name = kept.iter().find(|(of, _)| *of == address).map(|(_, name)| name.clone()).unwrap_or_default();
        Hung { address, name, what, candidates, is_found }
    };
    addresses.into_iter().map(hang).collect()
}

/// What a chip may be, of the chips that sit at its address. It is a guess until its ID was read.
fn may_be(candidates: &[String]) -> String {
    match candidates {
        [] => "unknown chip".to_owned(),
        [one] => format!("may be {one}"),
        several => format!("{} chips fit", several.len()),
    }
}

/// The narrow form: the levels in words, then a row for each chip.
fn list(ui: &mut Ui, bus: &mut TileBus, state: &BusState, chips: &[Hung]) {
    let words = ui.label(levels_text(levels(state, bus.lines().is_some())));
    Tip::new("SCL and SDA").text(LINES_ABOUT).show(words);
    for chip in chips {
        let is_picked = bus.picked() == Some(chip.address);
        let text = [format!("{:#04x}", chip.address), chip.name.clone(), chip.what.clone()];
        let text = text.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("  ");
        let row = ui.push_id(("sw_i2c_ui.row", chip.address), |ui| ui.selectable_label(is_picked, text)).inner;
        picks(ui, bus, chip, row);
    }
}

/// Names `shown` as the box or the row of `chip`, and picks the chip on a click.
fn picks(ui: &Ui, bus: &mut TileBus, chip: &Hung, shown: Response) {
    let is_picked = bus.picked() == Some(chip.address);
    shown.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, is_picked, chip.label()));
    ve_basics::hover_link(ui, ("sw_i2c_ui.chip", bus.bus().role(), bus.bus().path(), chip.address), &shown);
    let shown = Tip::new(chip.label()).text(chip.about()).show(shown);
    if shown.clicked() {
        bus.pick(Some(chip.address));
    }
}

/// The wide form: the two lines from the left to the right, each chip on them in a box. It scrolls to the side.
fn draw(ui: &mut Ui, bus: &mut TileBus, state: &BusState, chips: &[Hung]) {
    let t = Tokens::of_ui(ui);
    let levels = levels(state, bus.lines().is_some());
    ScrollArea::horizontal().id_salt("sw_i2c_ui.wires").show(ui, |ui| {
        let step = BOX.x + t.space.m;
        let boxes = chips.iter().fold(0.0, |width, _| width + step);
        let below = if chips.is_empty() { 0.0 } else { BOX.y + t.space.m };
        let size = vec2((NAMES_WIDTH + boxes).max(ui.available_width()), LINES_APART * 2.5 + below);
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let ys = [area.top() + LINES_APART * 0.5, area.top() + LINES_APART * 1.5];
        for ((name, level), y) in ["SCL", "SDA"].into_iter().zip(levels).zip(ys) {
            line(ui, &t, (name, level), Rect::from_min_max(pos2(area.left(), y), pos2(area.right(), y)));
        }
        let mut left = area.left() + NAMES_WIDTH;
        for chip in chips {
            let rect = Rect::from_min_size(pos2(left, area.top() + LINES_APART * 2.5), BOX);
            taps(ui, &t, rect, ys, levels);
            let id = ui.id().with(("sw_i2c_ui.box", chip.address));
            hang(ui, &t, bus, chip, (rect, id));
            left += step;
        }
    });
}

/// One line with its name and its level at the left, along `at`.
fn line(ui: &mut Ui, t: &Tokens, (name, level): (&str, LineLevel), at: Rect) {
    let ink = level.ink(t);
    let text = format!("{name} {}", level.word());
    ui.painter().text(at.left_center(), Align2::LEFT_CENTER, &text, t.type_scale.small.font_id(), ink);
    let wire = Stroke::new(t.stroke.medium, if level == LineLevel::Unknown { t.colors.line_strong } else { ink });
    ui.painter().hline(at.left() + NAMES_WIDTH..=at.right(), at.center().y, wire);
    let room = Rect::from_center_size(pos2(at.left() + NAMES_WIDTH * 0.5, at.center().y), vec2(NAMES_WIDTH, LINES_APART));
    let shown = ui.interact(room, ui.id().with(("sw_i2c_ui.line", name)), Sense::hover());
    shown.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &text));
    Tip::new(name).text(LINES_ABOUT).show(shown);
}

/// The two taps from the lines at `ys` down to the box at `rect`.
fn taps(ui: &Ui, t: &Tokens, rect: Rect, ys: [f32; 2], levels: [LineLevel; 2]) {
    let xs = [rect.center().x - TAPS_APART * 0.5, rect.center().x + TAPS_APART * 0.5];
    for ((x, y), level) in xs.into_iter().zip(ys).zip(levels) {
        let ink = if level == LineLevel::Unknown {
            t.colors.line_strong
        } else {
            level.ink(t)
        };
        ui.painter().vline(x, y..=rect.top(), Stroke::new(t.stroke.thin, ink));
        ui.painter().circle_filled(pos2(x, y), DOT, ink);
    }
}

/// The box of `chip`: its address, its name and what it may be. A click picks it.
fn hang(ui: &mut Ui, t: &Tokens, bus: &mut TileBus, chip: &Hung, (rect, id): (Rect, Id)) {
    let shown = ui.interact(rect, id, Sense::click());
    let is_picked = bus.picked() == Some(chip.address);
    let fill = match (is_picked, shown.hovered()) {
        (true, _) => t.colors.selection,
        (false, true) => t.colors.hover,
        (false, false) => t.colors.surface_raised,
    };
    let edge = if is_picked { t.colors.accent } else { t.colors.line_strong };
    let ink = if chip.is_found { t.colors.text } else { t.colors.text_muted };
    let radius = CornerRadius::same(t.radius.s);
    ui.painter().rect(rect, radius, fill, Stroke::new(t.stroke.thin, edge), StrokeKind::Inside);
    let inner = rect.shrink(t.space.s);
    let small = t.type_scale.small.font_id();
    let address = (format!("{:#04x}", chip.address), t.type_scale.monospace.font_id(), ink);
    let parts = [
        address,
        (chip.name.clone(), small.clone(), ink),
        (chip.what.clone(), small, t.colors.text_muted),
    ];
    let mut top = inner.top();
    for part in parts.into_iter().filter(|(text, _, _)| !text.is_empty()) {
        top += one_line(ui, part, Rect::from_min_max(pos2(inner.left(), top), inner.max));
    }
    picks(ui, bus, chip, shown);
}

/// Writes a text on one line from the top left of `room`, cut with "…" at its right; how high it is.
fn one_line(ui: &Ui, (text, font, ink): (String, FontId, Color32), room: Rect) -> f32 {
    let mut job = LayoutJob::single_section(text, TextFormat::simple(font, ink));
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.width());
    let galley = ui.painter().layout_job(job);
    let height = galley.size().y;
    ui.painter().galley(room.min, galley, ink);
    height
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_i2c::control::SPEED_PRESET;

    #[test]
    fn the_levels_of_a_bus_that_is_off_are_never_low() {
        for state in [
            BusState::Off { takes_from: None },
            BusState::NoLevel,
            BusState::Reading,
            BusState::On { config: None },
        ] {
            assert_eq!(levels_text(levels(&state, false)), "Levels not known", "{state:?}");
        }
        assert_eq!(levels_text(levels(&BusState::Off { takes_from: None }, true)), "Levels not known");
    }

    #[test]
    fn a_line_that_is_held_is_named() {
        let stuck = BusState::Stuck { scl_low: false, sda_low: true };
        assert_eq!(levels_text(levels(&stuck, true)), "SCL high, SDA low");
        assert_eq!(levels_text(levels(&BusState::On { config: None }, true)), "SCL high, SDA high");
    }

    #[test]
    fn the_speed_is_the_one_of_the_answer() {
        assert_eq!(state_text(&BusState::On { config: None }), "on, speed not known");
        let config = Some(control::on(SPEED_PRESET, None));
        assert_eq!(state_text(&BusState::On { config }), "on, 100 kHz");
    }

    #[test]
    fn several_chips_at_one_address_are_no_guess() {
        let known = ["TI BQ76952".to_owned(), "TI INA226".to_owned()];
        assert_eq!(may_be(&known[..1]), "may be TI BQ76952");
        assert_eq!(may_be(&known), "2 chips fit");
        assert_eq!(may_be(&[]), "unknown chip");
    }
}
