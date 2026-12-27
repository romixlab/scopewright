//! The bus drawn as two wires with its level, the pull-ups of the device and the chips that answered; a list in a
//! narrow tile (I2C-4). A click on the pull-ups switches them, one on a chip picks it.
//!
//! The levels of the lines are those the bus told with its last answer. While it is off both read low, which says
//! nothing, so they stand as "not known". High alone does not prove a pull-up: the plug holds idle lines up weakly.

use crate::bus::TileBus;
use crate::chips::{self, Chips};
use crate::power::{is_turned_on, no_pullups, pullups_refused, speed_text, switch_pullups, volts};
use crate::state::BusState;
use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Response, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use egui::{WidgetInfo, WidgetType, pos2, vec2};
use sw_i2c::ChipAddress;
use sw_i2c::control::{self, BusAnswer, BusRequest};
use ve_theme::props::{hint, notice};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_si::Volt;

/// In a tile narrower than this, in points, the wires are a list.
const WIDE_MIN: f32 = 560.0;
/// The size of the box of a chip, points.
const BOX: Vec2 = vec2(154.0, 42.0);
/// The room of the names and levels of the lines at their left, points.
const NAMES_WIDTH: f32 = 92.0;
/// Where the rail of the level, the two lines and the boxes are, points from the top.
const RAIL_AT: f32 = 10.0;
const LINES_AT: [f32; 2] = [50.0, 70.0];
const BOXES_AT: f32 = 86.0;
/// The room of the pull-ups on the lines, their words included, points.
const PULLUPS_WIDTH: f32 = 176.0;
/// Where the two resistors are in it, and where the words begin, points.
const RESISTORS_AT: [f32; 2] = [16.0, 46.0];
const WORDS_AT: f32 = 72.0;
/// The height and half the width of the zigzag of a resistor, points.
const ZIGZAG: Vec2 = vec2(4.0, 20.0);
/// The zigzag's turns.
const TURNS: usize = 6;
/// The height of what a click on the pull-ups takes, from the top to above the first line, points.
const PULLUPS_HEIGHT: f32 = 40.0;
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
    address: ChipAddress,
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
        format!("On the wires: {}", self.address)
    }

    /// Its name, else what it may be; that it did not answer always.
    fn words(&self) -> String {
        match (self.name.as_str(), self.is_found) {
            ("", _) => self.what.clone(),
            (name, true) => name.to_owned(),
            (name, false) => format!("{name}, {}", self.what),
        }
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
        format!("{}. {state} {fits} A click picks it, and what it holds shows below.", self.what)
    }
}

/// What the level of the lines is, for its tooltip.
const VIO_ABOUT: &str = "VIO, the voltage of a high line, as the dongle tells it.";
/// What the lines tell, for their tooltip.
const LINES_ABOUT: &str = "As the bus told with its last answer. Both are high while nobody talks. High alone does not prove a pull-up: the \
    plug holds idle lines up weakly.";

impl Wires {
    /// Takes the answers of this frame and draws it.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus, of_chips: &Chips) {
        self.take(bus);
        let state = bus.state();
        let chips = hung(bus, of_chips);
        let pullups = self.pullups(bus, &state);
        let is_switched = if ui.available_width() < WIDE_MIN {
            list(ui, bus, &state, (&chips, &pullups))
        } else {
            draw(ui, bus, &state, (&chips, &pullups))
        };
        if is_switched {
            let switched = switch_pullups(bus, pullups.is_on != Some(true));
            self.refused = switched.err().map(|why| format!("The pull-ups were not switched: {why}."));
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

    /// The pull-ups of the device and the level they pull to.
    fn pullups(&self, bus: &mut TileBus, state: &BusState) -> Pullups {
        let level = bus.pins().map(|(pins, _)| level_text(pins.model().vio));
        let is_on = bus.pins().map_or(self.pullups, |(pins, _)| pins.model().pullups);
        Pullups { is_on, level, off: pullups_off(bus, state, is_on) }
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
}

/// The pull-ups of the device as they are drawn.
#[derive(Debug, Clone)]
struct Pullups {
    /// Whether they are on; `None` while that is not known.
    is_on: Option<bool>,
    /// VIO in words; `None` for a device that tells none.
    level: Option<String>,
    /// Why a click cannot switch them.
    off: Option<String>,
}

/// What a click on the pull-ups does.
const PULLUPS_ABOUT: &str = "Two resistors of 2.2 kΩ in the dongle, from the lines to VIO. A click switches both. Leave them off when your \
    board has its own, or runs at another voltage.";

/// Where the bus stands, as a badge.
pub(crate) fn state_badge(ui: &mut Ui, state: &BusState) {
    ui.badge(
        state_text(state),
        tone(state),
        "Where the bus stands: whether it is on, at which speed, or what keeps it off.",
    );
}

/// VIO in words.
fn level_text(level: Option<Volt>) -> String {
    match level {
        None => "VIO not known".to_owned(),
        Some(level) if level.to_f64() <= 0.0 => "VIO off".to_owned(),
        Some(level) => format!("VIO {}", volts(&level)),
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
fn hung(bus: &mut TileBus, of_chips: &Chips) -> Vec<Hung> {
    let addresses = chips::addresses(bus);
    let hang = |address: ChipAddress| {
        let is_found = chips::has_answered(bus, address);
        let what = match (is_found, bus.found()) {
            (true, _) => of_chips.said(bus, address),
            (false, Some(_)) => "no answer".to_owned(),
            (false, None) => "not scanned yet".to_owned(),
        };
        let candidates = match bus.chips_at(address) {
            Some(Ok(chips)) => chips.iter().map(|chip| chip.chip.to_string()).collect(),
            _ => Vec::new(),
        };
        let name = bus.file().and_then(|file| file.chip(address)).map(|chip| chip.name.clone()).unwrap_or_default();
        Hung { address, name, what, candidates, is_found }
    };
    addresses.into_iter().map(hang).collect()
}

/// The narrow form: the level, the pull-ups and the lines in words, then a row for each chip. Whether the pull-ups were
/// clicked.
fn list(ui: &mut Ui, bus: &mut TileBus, state: &BusState, (chips, pullups): (&[Hung], &Pullups)) -> bool {
    let is_clicked = ui.horizontal_wrapped(|ui| {
        if let Some(level) = &pullups.level {
            ui.badge(level.as_str(), Tone::Neutral, VIO_ABOUT);
        }
        let button = ActionButton::new(pullups_text(pullups.is_on), PULLUPS_ABOUT).disabled_because(pullups.off.clone());
        let shown = ui.add(button);
        ve_basics::hover_link(ui, "sw_i2c_ui.pullups", &shown);
        let words = ui.label(levels_text(levels(state, bus.lines().is_some())));
        Tip::new("SCL and SDA").text(LINES_ABOUT).show(words);
        shown.clicked()
    });
    for chip in chips {
        let is_picked = bus.picked() == Some(chip.address);
        let text = format!("{}  {}", chip.address, chip.words());
        let row = ui.push_id(("sw_i2c_ui.row", chip.address), |ui| ui.selectable_label(is_picked, text)).inner;
        picks(ui, bus, chip, row);
    }
    is_clicked.inner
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

/// The wide form: the two lines from the left to the right, the pull-ups and each chip on them. It scrolls to the side.
/// Whether the pull-ups were clicked.
fn draw(ui: &mut Ui, bus: &mut TileBus, state: &BusState, (chips, pullups): (&[Hung], &Pullups)) -> bool {
    let t = Tokens::of_ui(ui);
    let levels = levels(state, bus.lines().is_some());
    let shown = ScrollArea::horizontal().id_salt("sw_i2c_ui.wires").show(ui, |ui| {
        let step = BOX.x + t.space.m;
        let boxes = chips.iter().fold(0.0, |width, _| width + step);
        let below = if chips.is_empty() { 0.0 } else { BOX.y };
        let size = vec2((NAMES_WIDTH + PULLUPS_WIDTH + boxes).max(ui.available_width()), BOXES_AT + below);
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let ys = LINES_AT.map(|at| area.top() + at);
        for ((name, level), y) in ["SCL", "SDA"].into_iter().zip(levels).zip(ys) {
            line(ui, &t, (name, level), Rect::from_min_max(pos2(area.left(), y), pos2(area.right(), y)));
        }
        let is_clicked = pull(ui, &t, area.min + vec2(NAMES_WIDTH, 0.0), pullups);
        let mut left = area.left() + NAMES_WIDTH + PULLUPS_WIDTH;
        for chip in chips {
            let rect = Rect::from_min_size(pos2(left, area.top() + BOXES_AT), BOX);
            taps(ui, &t, rect, ys, levels);
            let id = ui.id().with(("sw_i2c_ui.box", chip.address));
            hang(ui, &t, bus, chip, (rect, id));
            left += step;
        }
        is_clicked
    });
    shown.inner
}

/// The rail of the level at the top and the two resistors from it to the lines, from `at` on; whether they were clicked.
/// Resistors that are off hang from the rail and do not reach the lines.
fn pull(ui: &mut Ui, t: &Tokens, at: Pos2, pullups: &Pullups) -> bool {
    let room = Rect::from_min_size(at, vec2(PULLUPS_WIDTH, PULLUPS_HEIGHT));
    let sense = if pullups.off.is_none() { Sense::click() } else { Sense::hover() };
    let shown = ui.interact(room, ui.id().with("sw_i2c_ui.pull"), sense);
    let is_on = pullups.is_on == Some(true);
    shown.widget_info(|| WidgetInfo::labeled(WidgetType::Button, pullups.off.is_none(), pullups_text(pullups.is_on)));
    ve_basics::hover_link(ui, "sw_i2c_ui.pullups", &shown);
    if shown.has_focus() || (shown.hovered() && pullups.off.is_none()) {
        ui.painter().rect_filled(room, CornerRadius::same(t.radius.s), t.colors.hover);
    }
    let ink = if is_on { t.colors.accent } else { t.colors.text_muted };
    let wire = Stroke::new(t.stroke.medium, ink);
    let rail = at.y + RAIL_AT;
    ui.painter().hline(at.x..=at.x + RESISTORS_AT[1] + RESISTORS_AT[0], rail, wire);
    for (x, line) in RESISTORS_AT.into_iter().zip(LINES_AT) {
        let end = is_on.then_some(at.y + line);
        resistor(ui, pos2(at.x + x, rail), end, wire);
    }
    let words = resistors_text(pullups);
    let small = t.type_scale.small.font_id();
    let write = |y: f32, text: &str, ink: Color32| {
        ui.painter().text(pos2(at.x + WORDS_AT, y), Align2::LEFT_CENTER, text, small.clone(), ink);
    };
    let level_ink = if is_on { t.colors.accent } else { t.colors.text };
    let level = pullups.level.as_deref().unwrap_or("high level");
    write(rail, level, level_ink);
    write(rail + t.type_scale.small.line_height + t.space.xs, &words, t.colors.text_muted);
    let text = Rect::from_min_max(pos2(at.x + WORDS_AT, at.y), pos2(room.right(), rail + RAIL_AT));
    let named = ui.interact(text, ui.id().with("sw_i2c_ui.level"), Sense::hover());
    named.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, level));
    Tip::new("VIO").value(level).text(VIO_ABOUT).show(named);
    Tip::new(pullups_text(pullups.is_on))
        .text(PULLUPS_ABOUT)
        .off_because(pullups.off.as_deref())
        .show(shown)
        .clicked()
}

/// The resistors in words, at them; without their value for a device that is no Portwright.
fn resistors_text(pullups: &Pullups) -> String {
    let which = if pullups.level.is_some() { "2.2 kΩ" } else { "pull-ups" };
    let how = match pullups.is_on {
        Some(true) => "on",
        Some(false) => "off",
        None => "not known",
    };
    format!("{which} {how}")
}

/// A resistor hanging down from `top`, wired to `end` with a dot there; `None` for one that is not connected.
fn resistor(ui: &Ui, top: Pos2, end: Option<f32>, wire: Stroke) {
    let from = top.y + ZIGZAG.x;
    let turn = |nth: usize| {
        let side = if nth.is_multiple_of(2) { 1.0 } else { -1.0 };
        pos2(top.x + side * ZIGZAG.x, from + ZIGZAG.y * (nth as f32 + 0.5) / TURNS as f32)
    };
    let foot = pos2(top.x, from + ZIGZAG.y);
    let ends = [top, pos2(top.x, from)].into_iter().chain((0..TURNS).map(turn)).chain([foot]);
    let mut path: Vec<Pos2> = ends.collect();
    if let Some(end) = end {
        path.push(pos2(top.x, end));
        ui.painter().circle_filled(pos2(top.x, end), DOT, wire.color);
    }
    ui.painter().add(Shape::line(path, wire));
}

/// One line with its name and its level at the left, along `at`.
fn line(ui: &mut Ui, t: &Tokens, (name, level): (&str, LineLevel), at: Rect) {
    let ink = level.ink(t);
    let text = format!("{name} {}", level.word());
    ui.painter().text(at.left_center(), Align2::LEFT_CENTER, &text, t.type_scale.small.font_id(), ink);
    let wire = Stroke::new(t.stroke.medium, if level == LineLevel::Unknown { t.colors.line_strong } else { ink });
    ui.painter().hline(at.left() + NAMES_WIDTH..=at.right(), at.center().y, wire);
    let room = Rect::from_center_size(pos2(at.left() + NAMES_WIDTH * 0.5, at.center().y), vec2(NAMES_WIDTH, LINES_AT[1] - LINES_AT[0]));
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
    let parts = [
        (chip.address.to_string(), t.type_scale.monospace.font_id(), ink),
        (chip.words(), small, t.colors.text_muted),
    ];
    let mut top = inner.top();
    for part in parts {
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
}
