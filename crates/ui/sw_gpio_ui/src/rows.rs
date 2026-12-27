//! The line of one pin, and its level on the way to the live values.

use crate::request::{Ask, Control, Set, request};
use egui::{Align, Context, Rect, RichText, Ui, UiBuilder, WidgetInfo, WidgetType, vec2};
use std::collections::BTreeMap;
use sw_capture::Tick;
use sw_gpio::bank::{Bank, Pin, PinIndex, Reading};
use sw_lane_ui::PanelLane;
use sw_live::{Feeder, LiveItem, OwnValue};
use sw_panels::DevicePanel;
use ve_device::{Choice, State, row_with};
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
/// The longest time between two frames of a panel in view, 1 s: it is drawn as often as its levels are read, and more often
/// while a lane moves.
const UNSEEN_MAX: Tick = Tick(1_000_000_000);
/// What a level is called on its lane.
const LEVEL_WORDS: [(f64, &str); 2] = [(0.0, "low"), (1.0, "high")];
/// The least room of the level over time, which has the rest of its row: high enough for the highest level over the lowest,
/// and wide enough for a line beside them.
const LANE_LEAST: egui::Vec2 = vec2(56.0, 28.0);
/// The height of a line without a lane.
const LINE: f32 = 24.0;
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

/// What a held pin says of itself.
const HELD: &str = "Another function of the device uses this pin. It is free once that lets go.";
/// What the lane of a pin says that was off since the device is known.
const OFF: &str = "The pin is off: it has no level.";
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

/// The full name of the `item` of the pin `at` in the bank at `path`: `gpio[1].pin[3].mode`.
fn item_name(path: &str, at: PinIndex, item: &str) -> String {
    format!("{path}.pin[{}].{item}", at.get())
}

/// What the live values were given of one pin.
#[derive(Default)]
struct Given {
    /// The newest reading seen, which is not given again.
    last: Option<Reading>,
    /// Whether its value goes on: a level was given, and no gap since.
    goes_on: bool,
}

/// A frame that drew the panel.
#[derive(Clone, Copy)]
struct Drawn {
    /// Its number in its window: one that is not the next tells of frames without the panel.
    frame: u64,
    /// When it was, on the session's clock.
    at: Tick,
}

impl Drawn {
    /// Whether it is known when what came between this frame and `next` did: the panel was in view, and a reading wakes its
    /// window. A window that nobody sees may draw no frame at all, so a long time without one is not known either.
    fn leads_to(self, next: Self) -> bool {
        let is_next = self.frame == next.frame || self.frame.checked_add(1) == Some(next.frame);
        is_next && next.at.0.saturating_sub(self.at.0) <= UNSEEN_MAX.0
    }
}

/// The levels of a bank on their way to the live values: each reading once, and a gap where a pin has no level or nobody
/// knows when it was read.
#[derive(Default)]
pub(crate) struct Levels {
    given: BTreeMap<PinIndex, Given>,
    /// The last frame.
    drawn: Option<Drawn>,
}

impl Levels {
    /// Gives the live values what `device` read since the last frame, before the rows are drawn in the window of `ctx`. A
    /// device says no time with a level, so a reading stands at its arrival. A lost link is a gap of the feeder's own.
    pub fn give(&mut self, ctx: &Context, device: &DevicePanel<Bank>) {
        let now = Drawn {
            frame: ctx.cumulative_frame_nr(),
            at: Tick(device.lanes().commands().now().raw()),
        };
        let path = device.place().path.as_str();
        if device.state() != State::Ready {
            return self.skip(device.model(), now);
        }
        let Some(mut feeder) = device.feeder() else { return };
        let failed = |at| device.missing(&item_name(path, at, "input_level")).is_some();
        self.take((path, device.model()), failed, now, &mut feeder);
    }

    /// Passes over what `bank` read, in the frame `now` without a link: it is old once the link is back.
    fn skip(&mut self, bank: &Bank, now: Drawn) {
        self.drawn = Some(now);
        for (at, pin) in &bank.pins {
            self.given.insert(*at, Given { last: pin.reading().cloned(), goes_on: false });
        }
    }

    /// Gives `feeder` what is new in the bank at `path` in the frame `now`; `failed` says whether the last reading of a pin
    /// did. What came while the panel was not drawn has no known time: a gap from the frame before stands there, up to the
    /// next reading.
    fn take(&mut self, (path, bank): (&str, &Bank), failed: impl Fn(PinIndex) -> bool, now: Drawn, feeder: &mut Feeder) {
        let last = self.drawn.replace(now).filter(|last| !last.leads_to(now));
        // a level given in that frame stays
        let unseen = last.map(|last| Tick(last.at.0.saturating_add(1)));
        // another firmware may have other pins
        self.given.retain(|at, _| bank.pins.contains_key(at));
        for (at, pin) in &bank.pins {
            let given = self.given.entry(*at).or_default();
            let level = pin.level().filter(|_| unseen.is_none() && !failed(*at));
            let is_new = given.last.as_ref() != pin.reading();
            if is_new {
                given.last = pin.reading().cloned();
            }
            match level {
                Some(level) if is_new => {
                    feeder.put(&item_name(path, *at, "level"), OwnValue::Level(level.is_high()), now.at);
                    given.goes_on = true;
                }
                None if given.goes_on => {
                    feeder.miss(&item_name(path, *at, "level"), unseen.unwrap_or(now.at));
                    given.goes_on = false;
                }
                _ => {}
            }
        }
    }
}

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
        self.line(ui, LANE_LEAST.y, |ui| {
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
        self.line(ui, LINE, |ui| {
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

    /// The pin's name and what `add` puts beside it, `height` high. Out of view the line only keeps its place; the one next
    /// to the view is drawn, so the Tab key reaches it, and it comes into view then.
    fn line(&self, ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui)) {
        let room = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), height));
        let next = height + ui.spacing().item_spacing.y;
        if !ui.is_rect_visible(room.expand2(vec2(0.0, next))) {
            ui.allocate_space(room.size());
            return;
        }
        let drawn = ui.scope(|ui| {
            // the row starts as high as its lane, so all of it stands on one middle
            ui.spacing_mut().interact_size.y = height;
            row_with(ui, &self.name, NAME, add);
        });
        let row = drawn.response.rect;
        let focused = ui.memory(|memory| memory.focused()).and_then(|id| ui.ctx().read_response(id));
        if focused.is_some_and(|focused| focused.gained_focus() && row.intersects(focused.rect)) {
            ui.scroll_to_rect(row, None);
        }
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

    /// What the pin reads, and its level over time after it.
    fn level(&self, ui: &mut Ui) {
        let about = "What the pin reads, and its last 8 s.";
        let state = match self.missing("input_level") {
            Some(why) => State::not_now(why),
            None => self.device.state(),
        };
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
        self.lane(ui);
    }

    /// The level over time, in the rest of the row. In a narrow panel it reaches past the row's end and leaves the rows
    /// below as wide as they are.
    fn lane(&self, ui: &mut Ui) {
        let room = ui.available_rect_before_wrap();
        let size = vec2(room.width().max(LANE_LEAST.x), LANE_LEAST.y);
        let place = self.device.place();
        let item = LiveItem {
            role: place.role.clone(),
            name: item_name(&place.path, self.at, "level"),
        };
        let name = format!("{} level over time", self.name);
        // a pin that had a level shows it, and the gap since
        let why = match self.missing("input_level") {
            _ if self.pin.had_level() => None,
            Some(why) => Some(why),
            None => self.pin.is_off().then_some(OFF),
        };
        let mut inner = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(room.min, size)));
        PanelLane::new(&name, &item)
            .words(&LEVEL_WORDS)
            .size(size)
            .refused(why)
            .show(&mut inner, self.device.lanes());
        ui.allocate_space(vec2(room.width().max(0.0), size.y));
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
        self.device.missing(&item_name(&self.device.place().path, self.at, item))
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

#[cfg(test)]
mod tests {
    use super::{Bank, Drawn, Feeder, Levels, LiveItem, PinIndex, Tick};
    use sw_capture::{SessionClock, TickSpan};
    use sw_live::Live;
    use sw_tree::live::Model as _;
    use sw_tree::typed::Value;
    use ww_gpio::{Level, Mode};
    use ww_si::{Count, Millis};

    const PATH: &str = "gpio[1]";
    const ROLE: &str = "portwright0";

    /// The third pin of a bank whose levels go to live values of their own, at the times a test says.
    struct Bench {
        live: Live,
        feeder: Feeder,
        bank: Bank,
        levels: Levels,
        /// The number of the window's last frame.
        frames: u64,
    }

    impl Bench {
        /// The pin is an input, not read yet.
        fn new() -> Self {
            let live = Live::new(Count::new(1 << 20), SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
            let feeder = live.follow(ROLE, Millis::new(500));
            let mut bench = Self {
                live,
                feeder,
                bank: Bank::default(),
                levels: Levels::default(),
                frames: 0,
            };
            bench.set(Mode::Input);
            bench
        }

        fn set(&mut self, mode: Mode) {
            let value = Value::of("gpio[1].pin[3].mode", None, &mode).expect("a mode encodes");
            self.bank.take(&value).expect("a mode");
        }

        /// A round finds `level`, and it comes at `at`.
        fn read(&mut self, level: Level, at: Tick) {
            let value = Value::of("gpio[1].pin[3].input_level", None, &level).expect("a level encodes");
            self.bank.take(&value).expect("a level");
            self.frame(at);
        }

        /// The window's next frame, which draws the panel at `at`.
        fn next(&mut self, at: Tick) -> Drawn {
            self.frames += 1;
            Drawn { frame: self.frames, at }
        }

        /// A frame at `at`; without a reading before it, nothing came.
        fn frame(&mut self, at: Tick) {
            let now = self.next(at);
            self.levels.take((PATH, &self.bank), |_| false, now, &mut self.feeder);
        }

        /// A frame at `at` after the reading of the pin failed.
        fn fail(&mut self, at: Tick) {
            let now = self.next(at);
            self.levels.take((PATH, &self.bank), |pin: PinIndex| pin.get() == 3, now, &mut self.feeder);
        }

        /// A frame at `at` while the link is down.
        fn unlinked(&mut self, at: Tick) {
            let now = self.next(at);
            self.levels.skip(&self.bank, now);
        }

        /// The window draws `count` frames without the panel: another tab lies over it.
        fn hide(&mut self, count: u64) {
            self.frames += count;
        }

        /// The times and the bytes of the levels on the pin's track, and its gaps.
        fn track(&self) -> (Vec<(Tick, Vec<u8>)>, Vec<TickSpan>) {
            let item = LiveItem { role: ROLE.to_owned(), name: "gpio[1].pin[3].level".to_owned() };
            let lane = self.live.track(&item).expect("the pin has a track");
            let (run, store) = (lane.run.expect("the lane names its run"), self.live.captures().store());
            let snapshot = store.snapshot().expect("the store reads");
            let track = snapshot.runs.get(&run).and_then(|run| run.tracks.get(&lane.track)).expect("the track is there");
            let read = track.items(None, store.cache()).expect("the track reads");
            let items = read.items.iter().map(|item| (Tick(item.start), item.payload.to_vec())).collect();
            (items, store.gaps(run, lane.track))
        }

        /// When the panel was last drawn, in milliseconds; 0 before that.
        fn drawn_at(&self) -> i64 {
            self.levels.drawn.map_or(0, |last| last.at.0 / 1_000_000)
        }

        fn times(&self) -> Vec<Tick> {
            self.track().0.into_iter().map(|(at, _)| at).collect()
        }
    }

    /// `ms` after the session's start.
    fn at(ms: i64) -> Tick {
        Tick(ms * 1_000_000)
    }

    #[test]
    fn each_reading_is_given_once_at_its_arrival_a_late_round_included() {
        let mut bench = Bench::new();
        let arrivals = [at(500), at(1_000), at(2_900), at(3_400)];
        for arrival in arrivals {
            // the panel is in view and drawn while it waits
            while bench.drawn_at() + 100 < arrival.0 / 1_000_000 {
                bench.frame(at(bench.drawn_at() + 100));
            }
            bench.read(Level::High, arrival);
        }
        assert_eq!(bench.times(), arrivals, "a frame without a reading gives nothing");
    }

    #[test]
    fn a_level_that_never_changes_is_one_line_from_its_first_reading() {
        let mut bench = Bench::new();
        bench.frame(at(100));
        for round in 1..=4 {
            bench.read(Level::High, at(500 * round));
        }
        let (items, gaps) = bench.track();
        assert_eq!(items.first().map(|(at, _)| *at), Some(at(500)), "nothing before it");
        assert!(items.iter().all(|(_, level)| *level == items[0].1), "one level: {items:?}");
        assert!(gaps.is_empty(), "no gap: {gaps:?}");
    }

    #[test]
    fn a_high_and_a_low_are_two_levels() {
        let mut bench = Bench::new();
        bench.read(Level::High, at(500));
        bench.read(Level::Low, at(1_000));
        let (items, _) = bench.track();
        assert_eq!(items.len(), 2);
        assert_ne!(items[0].1, items[1].1);
    }

    #[test]
    fn a_pin_switched_off_and_on_again_has_a_gap() {
        let mut bench = Bench::new();
        bench.read(Level::High, at(500));
        bench.set(Mode::Analog);
        bench.read(Level::Low, at(1_000));
        bench.read(Level::Low, at(1_500));
        bench.set(Mode::Input);
        bench.frame(at(1_600));
        bench.read(Level::High, at(2_000));
        let (_, gaps) = bench.track();
        assert_eq!(bench.times(), [at(500), at(2_000)], "a reading of a pin that is off is no level, also not later");
        assert_has_gap(&gaps, (at(1_000), at(2_000)));
    }

    #[test]
    fn a_reading_that_failed_leaves_a_gap_until_the_next_one() {
        let mut bench = Bench::new();
        bench.read(Level::High, at(500));
        bench.fail(at(1_000));
        bench.fail(at(1_500));
        bench.read(Level::High, at(2_000));
        let (_, gaps) = bench.track();
        assert_eq!(bench.times(), [at(500), at(2_000)]);
        assert_has_gap(&gaps, (at(1_000), at(2_000)));
    }

    #[test]
    fn a_level_that_came_while_the_panel_was_hidden_gets_no_time() {
        let mut bench = Bench::new();
        bench.read(Level::High, at(500));
        bench.frame(at(600));
        bench.hide(5);
        bench.read(Level::Low, at(900));
        bench.frame(at(1_000));
        bench.read(Level::Low, at(1_400));
        let (_, gaps) = bench.track();
        assert_eq!(bench.times(), [at(500), at(1_400)], "the one that came unseen is not given, also not later");
        assert_has_gap(&gaps, (at(600), at(1_400)));
    }

    #[test]
    fn a_window_that_drew_nothing_for_long_knows_no_arrival() {
        let mut bench = Bench::new();
        bench.read(Level::High, at(500));
        bench.read(Level::High, at(60_000));
        bench.read(Level::High, at(60_500));
        let (_, gaps) = bench.track();
        assert_eq!(bench.times(), [at(500), at(60_500)]);
        assert_has_gap(&gaps, (at(500), at(60_500)));
    }

    #[test]
    fn a_level_from_before_the_link_was_lost_is_not_given_after_it() {
        let mut bench = Bench::new();
        bench.read(Level::High, at(500));
        let last = Value::of("gpio[1].pin[3].input_level", None, &Level::Low).expect("a level encodes");
        bench.bank.take(&last).expect("a level");
        bench.unlinked(at(1_000));
        bench.frame(at(1_500));
        bench.read(Level::High, at(2_000));
        assert_eq!(bench.times(), [at(500), at(2_000)]);
    }

    /// One gap covers the time between `from` and `to` and does not reach past `to`.
    fn assert_has_gap(gaps: &[TickSpan], (from, to): (Tick, Tick)) {
        let [gap] = gaps else { panic!("one gap, not {gaps:?}") };
        assert!(gap.start() <= Tick(from.0 + 1), "it starts late: {gap:?}");
        assert!(gap.end() > from, "it ends early: {gap:?}");
        assert!(gap.end() <= to, "it covers the next reading: {gap:?}");
    }
}
