//! A register read again and again (I2C-6): the choice of the time between two reads, and the last minute of every
//! register of the picked chip that is read so, on one time axis.
//!
//! The session reads and records; this shows what it recorded. A register is on a timer while its source is recorded,
//! so two tiles of one bus show the same, and one started by an agent is here too. The bus's file knows which registers
//! were read and how often: they are listed as stopped, and a click starts them, never the tile by itself.

mod lane;
mod read;
mod time;

use crate::bus::TileBus;
use egui::Ui;
use lane::Look;
use read::{Change, Chip, Lane, Seen};
use std::sync::Arc;
use std::time::Duration;
use sw_api::sw_session_api::ChangeKind;
use sw_i2c::ChipAddress;
use sw_i2c::bench::{BusFile, EVERY_MAX, EVERY_MIN, EVERY_PRESET, RegisterTimer, TIMERS_MAX};
use sw_i2c::watch::{TimedRegister, source_path};
use sw_panels::{Changes, Failed, every};
use sw_regmap::{ChipMap, ChipRegister, ChipValue};
use sw_regmap_ui::labelled_row;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::props::{Segmented, TextField};
use ve_theme::{ActionButton, UiExt as _};
use ww_si::Millis;

/// The row of the choice of the time, and what it is.
const AGAIN: (&str, &str) = ("Read again", "Reads the register on a timer and records each value.");

/// How often the values are read while a register is on a timer.
const REFRESH: Duration = Duration::from_millis(500);

/// The times offered, with what a choice says of each.
const TIMES: [(Millis<u32>, &str, &str); 3] = [
    (EVERY_PRESET, "100 ms", "Ten readings a second"),
    (Millis::new(1_000), "1 s", "One reading a second"),
    (Millis::new(10_000), "10 s", "Six readings a minute"),
];

/// Width of the field of another time, in points.
const TIME_WIDTH: f32 = 72.0;

/// The times under the lanes, from the oldest.
const AXIS: [&str; 4] = ["−60 s", "−40 s", "−20 s", "now"];

/// What a finished call gave.
enum Done {
    Seen(Chip, Result<Seen, String>),
    Set(Change, Result<(), String>),
    Shown(Result<(), String>),
}

/// How often a register is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Again {
    /// Only when the person asks.
    Off,
    /// At one of [TIMES].
    Every(Millis<u32>),
    /// At another time.
    Other,
}

/// The chart, and the choice of the time for the picked register.
#[derive(Default)]
pub(crate) struct Chart {
    feed: Option<Feed<Done, Failed, Changes>>,
    /// The chip that [Self::seen] is of.
    chip: Option<Chip>,
    /// `None` until the first read of the chip's timers.
    seen: Option<Seen>,
    /// The source of the register picked in the table, as last drawn.
    picked: Option<String>,
    /// The source of the register whose other time is being typed.
    typed: Option<String>,
    /// Why the last change was not done.
    failure: Option<String>,
    /// Why the last read of the timers failed.
    unread: Option<String>,
}

impl Chart {
    /// "Read again": how often `register` of the picked chip is read. For the detail of a register.
    pub(crate) fn again(&mut self, ui: &mut Ui, bus: &mut TileBus, register: &ChipRegister) {
        let Some(chip) = chip_of(bus) else {
            let why = "A timer reads a chip at a 7-bit address from 0x08 to 0x77 only".to_owned();
            labelled_row(ui, AGAIN, |ui| self.choice(ui, "", None, Some(&why)));
            return;
        };
        let path = source_path(&chip.bus, chip.address, register);
        self.picked = Some(path.clone());
        let map = map_of(bus, chip.address);
        let why_not = self.why_not(bus, &path, register, map.as_deref());
        let every = self.lane(&path).map(|lane| every_of(bus.file(), &chip, lane));
        let mut wanted = None;
        labelled_row(ui, AGAIN, |ui| {
            wanted = self.choice(ui, &path, every, why_not.as_ref());
            if self.typed.as_ref() == Some(&path) || every.is_some_and(is_other) {
                wanted = self.other(ui, every, why_not.as_ref()).map(Again::Every).or(wanted);
            }
            let shown = every.unwrap_or(EVERY_PRESET);
            if let Some(size) = size_text(bus, chip.address, register, map.as_deref(), shown) {
                let about = format!(
                    "About what the project grows by in an hour with a read every {}: each keeps its transfer and its value.",
                    every::text(shown)
                );
                ui.muted_label(size).on_hover_text(about);
            }
        });
        let timer = |every| RegisterTimer {
            address: chip.address,
            register: register.name.to_string(),
            every,
        };
        match (wanted, map) {
            (Some(Again::Off), _) if every.is_some() => {
                self.send(bus, Change::Stop(timer(every.unwrap_or(EVERY_PRESET)), path));
            }
            (Some(Again::Every(every)), Some(map)) => self.send(bus, Change::Start(timer(every), map)),
            _ => {}
        }
    }

    /// The chart, under the table: every register of the picked chip that is read on a timer, and those that were.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus) {
        self.poll(ui.ctx(), bus);
        let Some(chip) = self.chip.clone() else { return };
        let map = map_of(bus, chip.address).and_then(|id| bus.map(&id)).and_then(Result::ok);
        ui.push_id("sw_i2c_ui.chart", |ui| {
            self.lanes(ui, bus, (&chip, map.as_deref()));
            self.stopped(ui, bus, &chip);
            for why in self.failure.iter().chain(&self.unread) {
                let color = ui.tokens().colors.crit;
                ui.colored_label(color, why);
            }
        });
    }

    /// The lanes of `chip` over one time axis, and what the timeline shows of them.
    fn lanes(&mut self, ui: &mut Ui, bus: &TileBus, (chip, map): (&Chip, Option<&ChipMap>)) {
        let Some(seen) = &self.seen else { return };
        if seen.lanes.is_empty() {
            ui.muted_label("Turn the timer of a register on to see its value as a chart.");
            return;
        }
        let Some(now) = seen.now else {
            ui.muted_label("The first read is on its way.");
            return;
        };
        let prefix = chip.prefix();
        let (mut readings, mut missed) = (0_u64, 0_u64);
        for lane in &seen.lanes {
            let name = lane.path.strip_prefix(prefix.as_str()).unwrap_or(&lane.path);
            let look = Look {
                name,
                register: map.and_then(|map| register_of(map, name)),
                every: every_of(bus.file(), chip, lane),
                now,
                is_picked: self.picked.as_ref() == Some(&lane.path),
            };
            let (shown, lost) = ui.push_id(name, |ui| lane::draw(ui, lane, &look)).inner;
            readings = readings.saturating_add(shown.get());
            missed = missed.saturating_add(lost.get());
        }
        axis(ui);
        if let Some(why) = bus.state().why_not() {
            ui.muted_label(format!("The timers wait and go on by themselves: {why}"));
        }
        let told = match missed {
            0 => format!("{readings} readings."),
            missed => format!("{readings} readings, {missed} missed: the chip did not answer, or the read came late. A gap stays a gap."),
        };
        ui.label(told).on_hover_text("Of the last 60 s, all lanes together.");
        let tracks: Vec<_> = seen.lanes.iter().filter_map(|lane| lane.track).collect();
        let button = ActionButton::new("Show on the timeline", "Goes to these lanes on the timeline, over the same minute.")
            .disabled_because(tracks.is_empty().then_some("Nothing is recorded yet"));
        if ui.add(button).clicked()
            && let Some(feed) = &mut self.feed
        {
            let show = |api| sw_panels::answered(async move { Done::Shown(read::show(&api, tracks, now).await) });
            self.failure = feed.send(|| sw_panels::spawn(bus.api(), "i2c.show", show)).err().map(|full| full.to_string());
        }
    }

    /// The registers of `chip` that the bus's file knows as read on a timer and that are not read now.
    fn stopped(&mut self, ui: &mut Ui, bus: &mut TileBus, chip: &Chip) {
        if self.seen.is_none() {
            return;
        }
        let known = bus.file().map(|file| file.timers.clone()).unwrap_or_default();
        let map = map_of(bus, chip.address);
        let is_stopped = |timer: &RegisterTimer| timer.address == chip.address && !self.reads(chip, timer);
        let stopped: Vec<_> = known.into_iter().filter(is_stopped).collect();
        for timer in stopped {
            let why_not = self.why_not_start(bus, map.as_deref());
            let mut wanted = None;
            ui.horizontal(|ui| {
                ui.muted_label(format!("{}, every {}: stopped", timer.register, every::text(timer.every)));
                let start =
                    ActionButton::new(format!("Read {} again", timer.register), "Reads it on its timer from now on and records it.");
                if ui.add(start.disabled_because(why_not)).clicked()
                    && let Some(map) = &map
                {
                    wanted = Some(Change::Start(timer.clone(), map.clone()));
                }
                let forget = ActionButton::new(format!("Forget {}", timer.register), "Takes it off this list. What was recorded stays.");
                if ui.add(forget).clicked() {
                    self.failure = bus.change_file(|file| forget_timer(file, &timer)).err().map(|why| why.to_string());
                }
            });
            if let Some(change) = wanted {
                self.send(bus, change);
            }
        }
    }

    /// The segments of [Again] with the one in force; the one a click chose.
    fn choice(&mut self, ui: &mut Ui, path: &str, every: Option<Millis<u32>>, why_not: Option<&String>) -> Option<Again> {
        let is_typed = self.typed.as_deref() == Some(path);
        let now = match every {
            _ if is_typed => Again::Other,
            None => Again::Off,
            Some(every) if is_other(every) => Again::Other,
            Some(every) => Again::Every(every),
        };
        let mut chosen = now;
        let choice = Segmented::new(&mut chosen)
            .id_salt("sw_i2c_ui.again")
            .item(Again::Off, "Off", "Reads only when you ask");
        let choice = TIMES.iter().fold(choice, |choice, (every, label, about)| {
            choice.item_if(Again::Every(*every), *label, *about, why_not.cloned())
        });
        choice.item_if(Again::Other, "Other", "Any time from 10 ms up", why_not.cloned()).show(ui);
        if chosen == now {
            return None;
        }
        self.typed = (chosen == Again::Other).then(|| path.to_owned());
        Some(chosen)
    }

    /// The field of another time, holding `every`; the time typed.
    fn other(&mut self, ui: &mut Ui, every: Option<Millis<u32>>, why_not: Option<&String>) -> Option<Millis<u32>> {
        let now = every.map(every::text).unwrap_or_default();
        let field = TextField::new(&now)
            .label("Time between two reads")
            .hint("250 ms")
            .tooltip("The time between two reads, from 10 ms to 1 h: 250 ms, 2 s, 1 min")
            .disabled_because(why_not.cloned())
            .width(TIME_WIDTH)
            .show(ui);
        match every::parse(field.committed.as_deref()?, (EVERY_MIN, EVERY_MAX), "reads") {
            Ok(every) => {
                self.typed = None;
                Some(every)
            }
            Err(why) => {
                field.refuse(ui.ctx());
                self.failure = Some(why);
                None
            }
        }
    }

    /// Why `register`, whose source is at `path`, cannot be read on a timer or at another time now.
    fn why_not(&self, bus: &TileBus, path: &str, register: &ChipRegister, map: Option<&str>) -> Option<String> {
        if !matches!(register.value, ChipValue::Number(_)) {
            return Some("Only a register that reads as a number has a chart".to_owned());
        }
        if self.lane(path).is_some() {
            // it is recorded already: another time needs no bus
            return self.is_busy().then(busy);
        }
        self.why_not_start(bus, map)
    }

    /// Why no timer of the picked chip can start now.
    fn why_not_start(&self, bus: &TileBus, map: Option<&str>) -> Option<String> {
        let is_full = self.seen.as_ref().is_some_and(|seen| seen.lanes.len() >= TIMERS_MAX);
        match () {
            () if self.seen.is_none() => Some("The timers of the bus are not read yet".to_owned()),
            () if map.is_none() => Some("Give the chip a register map first".to_owned()),
            () if is_full => Some(format!("{TIMERS_MAX} registers are read on a timer, as many as may be")),
            () if self.is_busy() => Some(busy()),
            () => bus.state().why_not(),
        }
    }

    /// Whether a timer is being started or stopped.
    fn is_busy(&self) -> bool {
        self.feed.as_ref().is_some_and(|feed| feed.commands_waiting() > 0)
    }

    /// The lane of the source at `path`; `None` for a register that is not read on a timer.
    fn lane(&self, path: &str) -> Option<&Lane> {
        self.seen.as_ref()?.lanes.iter().find(|lane| lane.path == path)
    }

    /// Whether the register of `timer` is read now.
    fn reads(&self, chip: &Chip, timer: &RegisterTimer) -> bool {
        let prefix = chip.prefix();
        let is_it = |lane: &Lane| lane.path.strip_prefix(prefix.as_str()).is_some_and(|name| is_named(name, &timer.register));
        self.seen.as_ref().is_some_and(|seen| seen.lanes.iter().any(is_it))
    }

    /// Takes what came since the last frame, and reads the timers of the picked chip.
    fn poll(&mut self, ctx: &egui::Context, bus: &mut TileBus) {
        let chip = chip_of(bus);
        let is_other_chip = self.chip != chip;
        if is_other_chip {
            (self.chip, self.seen) = (chip, None);
            (self.picked, self.typed) = (None, None);
            (self.failure, self.unread) = (None, None);
        }
        let shows = |kind: &ChangeKind| matches!(kind, ChangeKind::Sources | ChangeKind::Capture);
        let feed = self.feed.get_or_insert_with(|| sw_panels::following(bus.api().clone(), shows));
        let Some(chip) = &self.chip else { return };
        if is_other_chip {
            feed.read_within(ctx, Duration::ZERO);
        }
        let before = self.seen.as_ref().and_then(|seen| seen.now);
        let (api, of) = (bus.api(), chip.clone());
        let look = move |api: sw_api::Caller| {
            let chip = of.clone();
            sw_panels::answered(async move {
                let seen = read::seen(&api, &chip, before).await;
                Done::Seen(chip, seen)
            })
        };
        let done = feed.poll(ctx, || sw_panels::run(api, Spec::read("i2c.timers"), look));
        for done in done {
            self.take(ctx, bus, done);
        }
    }

    fn take(&mut self, ctx: &egui::Context, bus: &mut TileBus, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Seen(chip, seen)) => self.saw(ctx, &chip, seen),
            Ok(Done::Set(change, Ok(()))) => {
                if let Change::Start(timer, _) = change {
                    self.failure = bus.change_file(|file| keep(file, timer)).err().map(|why| why.to_string());
                }
                if let Some(feed) = &mut self.feed {
                    feed.read_within(ctx, Duration::ZERO);
                }
            }
            Ok(Done::Shown(Ok(()))) => {}
            Ok(Done::Set(change, Err(why))) => self.failure = Some(refused(&change, &why)),
            Ok(Done::Shown(Err(why))) => self.failure = Some(format!("The timeline does not show it: {why}")),
            Err(failure) => self.failure = Some(format!("A request failed: {failure}")),
        }
    }

    /// Takes what a read of the timers of `chip` gave, and has the next one start while a register is read.
    fn saw(&mut self, ctx: &egui::Context, chip: &Chip, seen: Result<Seen, String>) {
        let Some(feed) = &mut self.feed else { return };
        if self.chip.as_ref() != Some(chip) {
            // another chip was picked meanwhile
            return feed.read_within(ctx, Duration::ZERO);
        }
        if !seen.as_ref().is_ok_and(|seen| seen.lanes.is_empty()) {
            feed.read_within(ctx, REFRESH);
        }
        match seen {
            Ok(seen) => (self.seen, self.unread) = (Some(seen), None),
            Err(why) => self.unread = Some(format!("The timers were not read: {why}")),
        }
    }

    /// Starts or stops a timer, as `change` tells.
    fn send(&mut self, bus: &TileBus, change: Change) {
        let Some(feed) = &mut self.feed else { return };
        let (role, path) = (bus.bus().role().to_owned(), bus.bus().path().to_owned());
        let set = |api| {
            sw_panels::answered(async move {
                let set = read::set(&api, (role.as_str(), path.as_str()), &change).await;
                Done::Set(change, set)
            })
        };
        let sent = feed.send(|| sw_panels::spawn(bus.api(), "i2c.timer", set));
        self.failure = sent.err().map(|full| full.to_string());
    }
}

/// The picked chip of `bus`; `None` for one at an address no timer reads.
fn chip_of(bus: &TileBus) -> Option<Chip> {
    let address = bus.picked()?.usual()?;
    Some(Chip {
        role: bus.bus().role().to_owned(),
        bus: bus.bus().path().to_owned(),
        address,
    })
}

/// The id of the register map that the chip at `address` was given.
fn map_of(bus: &TileBus, address: u8) -> Option<String> {
    bus.file()?.chip(ChipAddress::seven(address)?)?.map.clone()
}

/// Whether the lane `name` is that of `register`: its unit may stand behind the name.
fn is_named(name: &str, register: &str) -> bool {
    name.strip_prefix(register).is_some_and(|rest| rest.is_empty() || rest.starts_with(" ("))
}

/// The register of `map` whose lane is `name`.
fn register_of<'a>(map: &'a ChipMap, name: &str) -> Option<&'a ChipRegister> {
    map.named(name).or_else(|| map.named(name.rsplit_once(" (")?.0))
}

/// The time between two reads of `lane`: what the bus's file says, or for a timer that somebody else started the
/// shortest time between two values.
fn every_of(file: Option<&BusFile>, chip: &Chip, lane: &Lane) -> Millis<u32> {
    let prefix = chip.prefix();
    let name = lane.path.strip_prefix(prefix.as_str()).unwrap_or(&lane.path);
    let timers = file.map(|file| file.timers.as_slice()).unwrap_or_default();
    let known = timers.iter().find(|timer| timer.address == chip.address && is_named(name, &timer.register));
    known.map(|timer| timer.every).or_else(|| shortest(lane)).unwrap_or(EVERY_PRESET)
}

/// The shortest time between two values of `lane`, to the millisecond.
fn shortest(lane: &Lane) -> Option<Millis<u32>> {
    let one = Millis::new(1);
    let steps = lane.values.windows(2).filter_map(|pair| match pair {
        [a, b] => Some(read::reads_between(a.at, b.at, one).round()),
        _ => None,
    });
    let least = steps.fold(f64::INFINITY, f64::min);
    (1.0..=f64::from(u32::MAX)).contains(&least).then_some(Millis::new(least as u32))
}

/// Whether `every` is none of [TIMES].
fn is_other(every: Millis<u32>) -> bool {
    TIMES.iter().all(|(time, _, _)| *time != every)
}

/// Why `change` was not done.
fn refused(change: &Change, why: &str) -> String {
    match change {
        Change::Start(timer, _) => format!("{} is not read on a timer: {why}", timer.register),
        Change::Stop(timer, _) => format!("The timer of {} was not stopped: {why}", timer.register),
    }
}

fn busy() -> String {
    "A timer is being started or stopped".to_owned()
}

/// Writes `timer`, which was started, into `file`; with too many the oldest goes. One that is stopped stays there, to be
/// started again.
fn keep(file: &mut BusFile, timer: RegisterTimer) {
    forget_timer(file, &timer);
    if file.timers.len() >= TIMERS_MAX {
        file.timers.remove(0);
    }
    file.timers.push(timer);
}

fn forget_timer(file: &mut BusFile, timer: &RegisterTimer) {
    file.timers.retain(|known| (known.address, &known.register) != (timer.address, &timer.register));
}

/// What an hour of reads of `register` every `every` takes in the project: "1.4 MB/h".
fn size_text(bus: &mut TileBus, address: u8, register: &ChipRegister, map: Option<&str>, every: Millis<u32>) -> Option<String> {
    let map: Arc<ChipMap> = bus.map(map?)?.ok()?;
    let size = TimedRegister::new(&map, register, address)?.size_per_hour(every);
    Some(format!("{}/h", time::size_text(size)))
}

/// The times under the lanes.
fn axis(ui: &mut Ui) {
    ui.columns(AXIS.len(), |columns| {
        for (nth, (column, at)) in columns.iter_mut().zip(AXIS).enumerate() {
            let align = if nth + 1 == AXIS.len() {
                egui::Align::Max
            } else {
                egui::Align::Min
            };
            column.with_layout(egui::Layout::top_down(align), |ui| ui.muted_label(at));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use read::Value;
    use ww_si::Nanos;

    fn chip() -> Chip {
        Chip { role: "pw0".to_owned(), bus: "i2c[0]".to_owned(), address: 8 }
    }

    fn timer(register: &str, every: u32) -> RegisterTimer {
        RegisterTimer {
            address: 8,
            register: register.to_owned(),
            every: Millis::new(every),
        }
    }

    fn lane(name: &str, millis: &[i64]) -> Lane {
        let value = |&millis: &i64| Value { at: Nanos::new(millis * 1_000_000), number: 1.0 };
        Lane {
            path: format!("i2c[0].0x08.{name}"),
            track: None,
            values: millis.iter().map(value).collect(),
            unit: String::new(),
        }
    }

    #[test]
    fn a_started_timer_is_kept_once_with_its_last_time() {
        let mut file = BusFile::default();
        keep(&mut file, timer("Cell 1 Voltage", 100));
        keep(&mut file, timer("Cell 1 Voltage", 1_000));
        assert_eq!(file.timers, [timer("Cell 1 Voltage", 1_000)]);
        forget_timer(&mut file, &timer("Cell 1 Voltage", 100));
        assert_eq!(file.timers, []);
    }

    #[test]
    fn a_full_file_drops_the_oldest_timer() {
        let mut file = BusFile::default();
        (0..=TIMERS_MAX).for_each(|nth| keep(&mut file, timer(&nth.to_string(), 100)));
        assert_eq!(file.timers.len(), TIMERS_MAX);
        assert_eq!(file.timers[0], timer("1", 100));
    }

    #[test]
    fn the_time_of_a_timer_is_that_of_the_file_or_of_its_values() {
        let file = BusFile { timers: vec![timer("Power", 1_000)], ..BusFile::default() };
        let every = |lane: &Lane| every_of(Some(&file), &chip(), lane).get();
        assert_eq!(every(&lane("Power (W)", &[0, 200])), 1_000);
        assert_eq!(every(&lane("Cell 1 Voltage", &[0, 500, 750, 1_000])), 250, "somebody else started it");
        assert_eq!(every(&lane("Cell 1 Voltage", &[])), EVERY_PRESET.get());
    }

    #[test]
    fn a_lane_is_that_of_the_register_it_is_named_by() {
        assert!(is_named("Power", "Power"));
        assert!(is_named("Power (W)", "Power"));
        assert!(!is_named("Cell 10 Voltage", "Cell 1"));
        let map = ChipMap::from(sw_regmap::MAPS[0]);
        assert_eq!(register_of(&map, "Cell 1 Voltage").map(|register| register.address), Some(0x14));
        assert_eq!(register_of(&map, "Cell 1 Voltage (x)").map(|register| register.address), Some(0x14));
    }
}
