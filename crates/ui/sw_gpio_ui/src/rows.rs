//! The line of one pin.

use crate::request::{Ask, Control, Set, request};
use egui::{Align, RichText, Ui, WidgetInfo, WidgetType, vec2};
use sw_gpio::bank::{Bank, Pin, PinIndex};
use sw_panels::DevicePanel;
use ve_device::{Choice, Kind, Lane, State, row_with};
use ve_theme::Tip;
use ww_gpio::{Level, Mode, Pull, Speed};

/// The room of a pin's name.
pub(crate) const NAME: f32 = 30.0;
/// The room between two parts of a line.
const GAP: f32 = 5.0;
/// The room of the modes, the pulls, the levels to drive and the speeds.
const MODES: f32 = 132.0;
const PULLS: f32 = 102.0;
const DRIVES: f32 = 48.0;
const SPEEDS: f32 = 260.0;
/// The room of the text in place of the modes and pulls of a pin that is held.
const HOLDER: egui::Vec2 = vec2(MODES + GAP + PULLS, 24.0);
/// The room of the level's last seconds.
const LANE: egui::Vec2 = vec2(40.0, 18.0);
/// The room of the level now.
const LEVEL: egui::Vec2 = vec2(12.0, 24.0);
/// Where the pulls, the levels to drive and the level start.
const PULL_AT: f32 = NAME + MODES + 2.0 * GAP;
const DRIVE_AT: f32 = PULL_AT + PULLS + GAP;
const LEVEL_AT: f32 = DRIVE_AT + DRIVES + GAP;
/// The names over the columns; the modes stand under the bank's own name.
pub(crate) const COLUMNS: [(f32, Align, &str); 3] = [
    (PULL_AT, Align::LEFT, "pull"),
    (DRIVE_AT, Align::LEFT, "drive"),
    (LEVEL_AT, Align::LEFT, "level"),
];
/// The top of the trace: a high stays a little under it.
const TRACE_TOP: f32 = 1.2;

/// What a held pin says of itself.
const HELD: &str = "Another function of the device uses this pin. It is free once that lets go.";
/// Why a mode, a pull or a speed is off for good.
const NOT_OFFERED: &str = "This pin cannot do this.";

/// The pulls and the speeds, each its label and what it does.
const PULL_ITEMS: [(Pull, &str, &str); 3] = [
    (Pull::None, "none", "Nothing holds the pin."),
    (Pull::Up, "up", "A resistor holds the pin high while nothing drives it."),
    (Pull::Down, "down", "A resistor holds the pin low while nothing drives it."),
];
const SPEED_ITEMS: [(Speed, &str, &str); 4] = [
    (Speed::Slow, "Slow", "The slowest edges: the least ringing and noise."),
    (Speed::Medium, "Medium", "For signals of a few MHz."),
    (Speed::Fast, "Fast", "For signals of tens of MHz."),
    (Speed::VeryFast, "Very fast", "The fastest edges: they ring on a long wire."),
];

/// One pin of the table.
pub(crate) struct Row<'a> {
    device: &'a DevicePanel<Bank>,
    line: usize,
    at: PinIndex,
    pin: &'a Pin,
    /// What the pin is called: `H0`, or its number.
    name: String,
    /// Who has it, when that is another function: `held by UART`. No control of it can be used then.
    held: Option<String>,
}

impl<'a> Row<'a> {
    /// The pin `pin`, the one numbered `at`, on the line `line` of the table.
    pub fn new(device: &'a DevicePanel<Bank>, line: usize, at: PinIndex, pin: &'a Pin) -> Self {
        let name = pin.name().map_or_else(|| at.get().to_string(), ToOwned::to_owned);
        let held = device.model().holder(pin).map(|holder| format!("held by {holder}"));
        Self { device, line, at, pin, name, held }
    }

    /// Mode, pull, drive and level.
    pub fn show(&self, ui: &mut Ui, asks: &mut Vec<Ask>) {
        row_with(ui, &self.name, NAME, |ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            if let Some(held) = &self.held {
                let text = RichText::new(held).weak();
                let shown = ui.add_sized(HOLDER, egui::Label::new(text).truncate());
                Tip::new(self.name.as_str()).value(held.as_str()).text(HELD).show(shown);
            } else {
                self.modes(ui, asks);
                self.pulls(ui, asks);
            }
            self.drives(ui, asks);
            self.level(ui);
        });
    }

    /// The speed of its edges.
    pub fn show_speed(&self, ui: &mut Ui, asks: &mut Vec<Ask>) {
        row_with(ui, &self.name, NAME, |ui| {
            let name = format!("{} speed", self.name);
            let state = self.state(Control::Speed, "speed", None);
            let picked = SPEED_ITEMS.iter().position(|(speed, ..)| self.pin.speed == Some(*speed));
            let mut choice = Choice::new(&name, "How fast the output changes.", picked).width(SPEEDS);
            for (speed, label, about) in SPEED_ITEMS {
                choice = offered(choice, self.pin.can_speed(speed), (label, about));
            }
            let wanted = choice.state(state).link(self.link()).show(ui).wanted;
            let speed = wanted.and_then(|at| SPEED_ITEMS.get(at));
            asks.extend(speed.map(|(speed, ..)| self.ask(Set::Speed(*speed))));
        });
    }

    fn modes(&self, ui: &mut Ui, asks: &mut Vec<Ask>) {
        let items = [
            (self.off(), "Off", "High impedance, and the analog input reads."),
            (Mode::Input, "In", "Input: reads the level."),
            (Mode::PushPullOutput, "Out", "Output: drives high and low."),
            (Mode::OpenDrainOutput, "Open", "Open drain: drives low only, a pull-up makes high."),
        ];
        let picked = if self.pin.is_off() {
            Some(0)
        } else {
            items.iter().position(|(mode, ..)| self.pin.mode == Some(*mode))
        };
        let name = format!("{} mode", self.name);
        let mut choice = Choice::new(&name, "What the pin does.", picked).width(MODES);
        for (mode, label, about) in items {
            choice = offered(choice, self.pin.can_mode(mode), (label, about));
        }
        let wanted = choice.state(self.state(Control::Mode, "mode", None)).link(self.link()).show(ui).wanted;
        asks.extend(wanted.and_then(|at| items.get(at)).map(|(mode, ..)| self.ask(Set::Mode(*mode))));
    }

    /// The mode of a pin that is off: the one that also reads the analog input, where the pin has it.
    fn off(&self) -> Mode {
        if self.pin.can_mode(Mode::Analog) == Some(false) {
            Mode::HighZ
        } else {
            Mode::Analog
        }
    }

    fn pulls(&self, ui: &mut Ui, asks: &mut Vec<Ask>) {
        let is_used = self.pin.uses_pull();
        let why = (!is_used).then_some("Only an input or an open drain uses a pull.");
        let pull = self.pin.pull.filter(|_| is_used);
        let picked = PULL_ITEMS.iter().position(|(item, ..)| pull == Some(*item));
        let name = format!("{} pull", self.name);
        let mut choice = Choice::new(&name, "What holds the pin while nothing drives it.", picked).width(PULLS);
        for (pull, label, about) in PULL_ITEMS {
            choice = offered(choice, self.pin.can_pull(pull), (label, about));
        }
        let wanted = choice.state(self.state(Control::Pull, "pull", why)).link(self.link()).show(ui).wanted;
        asks.extend(wanted.and_then(|at| PULL_ITEMS.get(at)).map(|(pull, ..)| self.ask(Set::Pull(*pull))));
    }

    fn drives(&self, ui: &mut Ui, asks: &mut Vec<Ask>) {
        let is_driving = self.pin.is_driving();
        let why = (!is_driving).then_some("Only an output drives a level.");
        let picked = self.pin.output.filter(|_| is_driving).map(|level| usize::from(level.is_high()));
        let high = match self.pin.mode {
            Some(Mode::OpenDrainOutput) => "Lets go: the pull-up makes high.",
            _ => "Drives high.",
        };
        let name = format!("{} drive", self.name);
        let choice = Choice::new(&name, "The level the output drives.", picked).width(DRIVES);
        let state = self.state(Control::Drive, "output_level", why);
        let asked = choice.item("0", "Drives low.").item("1", high).state(state).link(self.link()).show(ui);
        let level = asked.wanted.map(|at| if at == 0 { Level::Low } else { Level::High });
        asks.extend(level.map(|level| self.ask(Set::Drive(level))));
    }

    /// What the pin reads, and its last seconds.
    fn level(&self, ui: &mut Ui) {
        let about = "What the pin reads, and its last 8 s.";
        let state = match self.missing("input_level") {
            Some(why) => State::not_now(why),
            None => self.device.state(),
        };
        let trace = self.pin.trace();
        // no name: the lane is too narrow to say "no data yet", the level beside it is a dash then
        ui.add(Lane::new("", about).trace(Kind::Header, &trace, TRACE_TOP).size(LANE).state(state.clone()));
        let digit = match self.pin.level() {
            Some(Level::High) => "1",
            Some(Level::Low) => "0",
            None => "–",
        };
        let text = if state == State::Ready {
            RichText::new(digit).strong()
        } else {
            RichText::new(digit).weak()
        };
        let shown = ui.add_sized(LEVEL, egui::Label::new(text));
        let said = format!("{} level {digit}", self.name);
        shown.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &said));
        Tip::new(format!("{} level", self.name)).value(digit).text(about).show(shown);
    }

    /// The state of the control `control`, which shows the pin's `item`; `why` it is of no use in the pin's mode.
    fn state(&self, control: Control, item: &str, why: Option<&str>) -> State {
        let state = request(self.line, control).map_or_else(|| self.device.state(), |request| self.device.state_of(request));
        // a pin not read yet, on its way or gone says so before anything else
        if !state.takes_input() {
            return state;
        }
        let held = self.held.as_ref().map(|_| HELD);
        match held.or(self.missing(item)).or(why) {
            Some(why) => State::not_now(why),
            None => state,
        }
    }

    /// Why the pin's `item` cannot be had.
    fn missing(&self, item: &str) -> Option<&str> {
        self.device.missing(&format!("{}.pin[{}].{item}", self.device.place().path, self.at.get()))
    }

    /// What lights up together: every control of the pin.
    fn link(&self) -> (&str, u32) {
        (self.device.place().path.as_str(), self.at.get())
    }

    fn ask(&self, set: Set) -> Ask {
        Ask { pin: self.at, line: self.line, name: self.name.clone(), set }
    }
}

/// `choice` with the item `label`, which is off when the pin says that it cannot do it.
fn offered<'c>(choice: Choice<'c>, can: Option<bool>, (label, about): (&'c str, &'c str)) -> Choice<'c> {
    match can {
        Some(false) => choice.item_off(label, NOT_OFFERED),
        _ => choice.item(label, about),
    }
}
