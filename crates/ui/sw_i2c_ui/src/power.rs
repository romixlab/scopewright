//! The bar with the speed, the scan and the way to turn the bus off, and below the wires how the bus is set up: the
//! level, the pull-ups, the stretch timeout and the button that turns it on. Above them it names what keeps the bus from
//! being used, and the step that helps (I2C-4). Once the bus is on they fold to one line.
//!
//! What a click does runs as the steps of a [Run], over the frames. The level is never kept: another board may be
//! plugged in the next time. The speed, the stretch timeout and the place of the pull-ups go into the bus's file.

mod run;
mod why;

pub(crate) use run::volts;

use crate::bus::{NotNow, TileBus};
use crate::chips::Chips;
use crate::state::{BusPins, BusState};
use crate::tile::NARROW;
use crate::wires::state_badge;
use egui::{Align, Layout, Ui};
use portwright_api::TargetState;
use run::{Progress, Run, Step, Wanted, is_near, millivolts, too_high};
use std::ops::RangeInclusive;
use sw_i2c::control::{BusRequest, SPEED_MAX, SPEED_MIN, SPEED_PRESET, STRETCH_MAX};
use sw_portwright::pins::found;
use sw_regmap_ui::{control_row, labelled_row};
use ve_theme::props::{ScalarField, Segmented, hint, notice};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use why::{Seen, cause_text, free_off, level_off, measure_off, needs_on, pullups_about, turn_on_about, turn_on_off};
use ww_si::{Hertz, Hz, Millis, Overflow, Prefix, Rounding, Volt};

/// The levels to choose from.
const LEVELS: [(&str, Volt); 4] = [
    ("1.2 V", millivolts(1_200)),
    ("1.8 V", millivolts(1_800)),
    ("2.5 V", millivolts(2_500)),
    ("3.3 V", millivolts(3_300)),
];
/// The stretch timeout a person starts from when they set one: what most adapters use by themselves.
const STRETCH_FIRST: Millis<u32> = Millis::new(25);
/// The shortest stretch timeout.
const STRETCH_MIN: Millis<u32> = Millis::new(1);
/// The room of a number, points.
const NUMBER_WIDTH: f32 = 96.0;

/// What the tile keeps between frames for it.
#[derive(Debug, Default)]
pub(crate) struct Power {
    /// The level a person chose; `None` for the one the device has.
    level: Option<Volt>,
    /// The number in the field of the speed while "Other" is chosen.
    speed: Option<Hz<u32>>,
    /// The number in the field of the stretch timeout while one is set.
    stretch: Option<Millis<u32>>,
    /// The steps at work.
    run: Option<Run>,
    /// What the last click came to when it was refused.
    stopped: Option<String>,
    /// Whether the bus was asked what it can do.
    is_asked: bool,
}

/// Whether the bus is on, a line that is held low included.
pub(crate) const fn is_turned_on(state: &BusState) -> bool {
    matches!(state, BusState::On { .. } | BusState::Stuck { .. })
}

/// Why the pull-ups of the bus cannot be switched from here; `None` when they can.
pub(crate) fn no_pullups(bus: &mut TileBus) -> Option<String> {
    if let Some((_, which)) = bus.pins() {
        return (which == BusPins::Header).then(|| "The header has no pull-ups of its own: fit resistors on your board".to_owned());
    }
    let can = bus.capabilities().map(|can| can.pullups);
    (can == Some(false)).then(|| "This device has no pull-ups that can be switched".to_owned())
}

/// Keeps where the pull-ups are, and switches those in the device at once while the bus is on.
///
/// # Errors
///
/// [NotNow] when the file cannot be changed or too many requests wait.
pub(crate) fn switch_pullups(bus: &mut TileBus, is_on: bool) -> Result<(), NotNow> {
    bus.change_file(|file| file.pullups = is_on)?;
    if is_turned_on(&bus.state()) {
        bus.ask(BusRequest::SetPullups(is_on))?;
    }
    Ok(())
}

/// Why the pull-ups in the device may not be switched on at the level it has: the board was measured to be lower.
pub(crate) fn pullups_refused(bus: &mut TileBus) -> Option<String> {
    let (pins, _) = bus.pins().filter(|(_, which)| *which == BusPins::Sbu)?;
    let pins = pins.model();
    too_high(pins, pins.vio)
}

/// `speed` in kilohertz: "100 kHz", "97.7 kHz".
pub(crate) fn speed_text(speed: Hz<u32>) -> String {
    let text = format!("{:.1}", Hertz::base(speed.get()).to_f64_in(Prefix::Kilo));
    format!("{} kHz", text.trim_end_matches(".0"))
}

impl Power {
    /// Takes the answers of this frame and draws the bar: the state, the speed, Scan and what it found at the left, Add a
    /// chip and Turn off at the right end.
    pub(crate) fn bar(&mut self, ui: &mut Ui, bus: &mut TileBus, chips: &mut Chips) {
        self.look_up(bus);
        self.take(bus);
        let seen = self.seen(bus);
        let is_narrow = ui.available_width() < NARROW;
        control_row(ui, |ui| {
            state_badge(ui, &seen.state);
            self.speed(ui, bus, &seen);
            self.scan_button(ui, bus, &seen);
            chips.count(ui, bus);
            if is_narrow {
                chips.add_button(ui);
                return self.off_button(ui, bus, &seen);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.off_button(ui, bus, &seen);
                chips.add_button(ui);
            });
        });
    }

    /// How the bus is set up, below the wires: open until it is on, then one line that a click opens.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus) {
        let seen = self.seen(bus);
        cause(ui, &seen);
        if matches!(seen.state, BusState::On { .. }) {
            let text = set_up(bus, &seen);
            let (fold, _) = ve_basics::fold_rest(ui, "sw_i2c_ui.power", text, |ui| self.rows(ui, bus, &seen));
            Tip::new("How the bus is set up")
                .text("Shows or hides the level, the pull-ups, the stretch timeout and the way to free the bus.")
                .show(fold);
        } else {
            self.rows(ui, bus, &seen);
        }
        self.outcome(ui, bus);
        if let Some((pins, _)) = bus.pins() {
            pins.question(ui);
        }
    }

    fn rows(&mut self, ui: &mut Ui, bus: &mut TileBus, seen: &Seen) {
        self.level_row(ui, bus, seen);
        self.pullups_row(ui, bus, seen);
        self.stretch_row(ui, bus, seen);
        self.buttons(ui, bus, seen);
    }

    /// Asks a device that is no Portwright once whether it has pull-ups.
    fn look_up(&mut self, bus: &mut TileBus) {
        let is_there = !matches!(bus.state(), BusState::Reading | BusState::Away { .. });
        if self.is_asked || !is_there || bus.pins().is_some() {
            return;
        }
        // with too many requests waiting it is asked in a later frame
        self.is_asked = bus.ask(BusRequest::Capabilities).is_ok();
    }

    /// Takes what came in this frame.
    fn take(&mut self, bus: &mut TileBus) {
        let Some(run) = &mut self.run else {
            return self.take_pullups(bus);
        };
        match run.go_on(bus) {
            Progress::Goes => return,
            // the level is the device's now
            Progress::Ended => self.level = None,
            Progress::Stopped(step, why) => {
                let why = why.trim_end_matches('.');
                self.stopped = Some(format!("Stopped at {step}: {why}. The steps before it stay done."));
            }
        }
        self.run = None;
    }

    /// Takes the answer to pull-ups that were switched alone.
    fn take_pullups(&mut self, bus: &mut TileBus) {
        let of_pullups = |request: &BusRequest| matches!(request, BusRequest::SetPullups(_));
        let Some(why) = bus.answers().iter().find(|answered| of_pullups(&answered.request)).map(run::refused) else {
            return;
        };
        if let Some(why) = why {
            self.stopped = Some(format!("The pull-ups were not switched: {why}."));
        }
        run::look_again(bus);
    }

    fn seen(&self, bus: &mut TileBus) -> Seen {
        let state = bus.state();
        let pins = bus.pins().map(|(pins, which)| (pins.model().clone(), which));
        let has = pins.as_ref().and_then(|(pins, _)| pins.vio).filter(|level| level.to_f64() > 0.0);
        let off = match &state {
            BusState::Reading | BusState::Away { .. } => state.why_not(),
            _ => self.run.as_ref().map(|run| format!("At work: {}", run.at())),
        };
        Seen {
            level: self.level.or(has),
            off,
            no_pullups: no_pullups(bus),
            is_pulled: bus.file().is_some_and(|file| file.pullups),
            state,
            pins,
        }
    }

    /// Starts the steps from the first to the last of `steps`.
    fn start(&mut self, bus: &TileBus, seen: &Seen, steps: (Step, Step)) {
        let file = bus.file();
        let wanted = Wanted {
            level: seen.level.filter(|_| seen.pins.is_some()),
            pullups: seen.no_pullups.is_none().then_some(seen.is_pulled),
            speed: file.and_then(|file| file.speed).unwrap_or(SPEED_PRESET),
            stretch: file.and_then(|file| file.stretch_timeout),
        };
        self.stopped = None;
        self.run = Some(Run::new(steps, wanted));
    }

    /// Says why a change of the file was not taken.
    fn kept(&mut self, kept: Result<(), NotNow>) {
        if let Err(why) = kept {
            self.stopped = Some(format!("Not changed: {why}."));
        }
    }

    fn level_row(&mut self, ui: &mut Ui, bus: &TileBus, seen: &Seen) {
        let Some((pins, _)) = &seen.pins else {
            hint(ui, "The level of the lines is not set from here: this device has no VIO that can be.");
            return;
        };
        labelled_row(ui, ("Level", "The voltage of a high line, VIO. Set it to the one your board runs at."), |ui| {
            let mut picked = LEVELS
                .iter()
                .map(|(_, level)| *level)
                .find(|level| seen.level.is_some_and(|now| is_near(&now, level)));
            let levels = LEVELS.iter().fold(Segmented::new(&mut picked).id_salt("sw_i2c_ui.level"), |levels, (name, level)| {
                let about = "It is set when the bus is turned on, and at once while the bus is on. Everything on these pins gets it.";
                levels.item_if(Some(*level), *name, about, level_off(seen, pins, *level))
            });
            if levels.show(ui).changed() {
                self.level = picked;
                if seen.is_turned_on() {
                    let seen = Seen { level: picked, ..seen.clone() };
                    self.start(bus, &seen, (Step::Level, Step::Settle));
                }
            }
            let about = "Measures the level your board holds the lines at and sets VIO to it. It needs pull-ups on your board and \
                takes up to 1 s. VIO goes to 3.3 V meanwhile, and the pull-ups in the dongle go off.";
            if ui.add(ActionButton::new("Measure", about).disabled_because(measure_off(seen, pins))).clicked() {
                self.start(bus, seen, (Step::Measure, Step::Measure));
            }
            if let Some(target) = pins.target.as_ref().filter(|target| target.state != TargetState::NotMeasured) {
                let said = ui.muted_label(found(target));
                Tip::new("Last measurement")
                    .text("What the dongle found on SBU1 and SBU2 when it last measured.")
                    .show(said);
            }
        });
    }

    fn pullups_row(&mut self, ui: &mut Ui, bus: &mut TileBus, seen: &Seen) {
        labelled_row(ui, ("Pull-ups", "The resistors that hold both lines high while nobody talks."), |ui| {
            let mut is_pulled = seen.is_pulled && seen.no_pullups.is_none();
            let off = seen.off.clone().or_else(|| seen.no_pullups.clone());
            let too_high = off.clone().or_else(|| seen.too_high(seen.level));
            let shown = Segmented::new(&mut is_pulled)
                .id_salt("sw_i2c_ui.pullups")
                .item_if(false, "On my board", "Your board has its own resistors. The device's stay off.", off)
                .item_if(true, "In the dongle", pullups_about(seen), too_high)
                .show(ui);
            ve_basics::hover_link(ui, "sw_i2c_ui.pullups", &shown);
            if shown.changed() {
                let kept = switch_pullups(bus, is_pulled);
                self.kept(kept);
            }
        });
    }

    /// The choice of the speed, with the field of another one once that is chosen.
    fn speed(&mut self, ui: &mut Ui, bus: &mut TileBus, seen: &Seen) {
        let kept = bus.file().and_then(|file| file.speed).unwrap_or(SPEED_PRESET);
        let is_usual = kept == SPEED_PRESET || kept == SPEED_MAX;
        let mut wanted = None;
        let mut picked = Some(kept).filter(|_| is_usual && self.speed.is_none());
        let off = || seen.off.clone();
        let other = "Any speed from 10 to 400 kHz. The dongle answers with the speed it really set: that one stands at the left.";
        let shown = Segmented::new(&mut picked)
            .id_salt("sw_i2c_ui.speed")
            .item_if(Some(SPEED_PRESET), "100 kHz", "Standard mode: every chip takes it.", off())
            .item_if(Some(SPEED_MAX), "400 kHz", "Fast mode: most chips take it. It needs stronger pull-ups.", off())
            .item_if(None, "Other", other, off())
            .show(ui);
        if shown.changed() {
            self.speed = picked.is_none().then_some(kept);
            wanted = picked;
        }
        if picked.is_none() {
            let mut typed = kilohertz(self.speed.unwrap_or(kept));
            let range = f64::from(kilohertz(SPEED_MIN))..=f64::from(kilohertz(SPEED_MAX));
            let edited = number(ui, &mut typed, ("kHz", other), range, off());
            if edited != Edited::No {
                self.speed = Hertz::kilo(typed).to_fixed();
            }
            if edited == Edited::Done {
                wanted = self.speed;
            }
        }
        if let Some(speed) = wanted {
            let kept = bus.change_file(|file| file.speed = Some(speed));
            self.set_up_again(bus, seen, kept);
        }
    }

    fn stretch_row(&mut self, ui: &mut Ui, bus: &mut TileBus, seen: &Seen) {
        let kept = bus.file().and_then(|file| file.stretch_timeout);
        let mut wanted = None;
        let about = "How long a chip may hold the clock low while it works. A transfer that waits longer ends with an error.";
        labelled_row(ui, ("Stretch", about), |ui| {
            let mut is_set = kept.is_some();
            let shown = Segmented::new(&mut is_set)
                .id_salt("sw_i2c_ui.stretch")
                .item_if(false, "Device's own", "The time the device uses when none is given.", seen.off.clone())
                .item_if(true, "At most", "A time of your own, for a chip that needs longer.", seen.off.clone())
                .show(ui);
            if shown.changed() {
                self.stretch = None;
                wanted = Some(is_set.then_some(STRETCH_FIRST));
            }
            let off = seen.off.clone().or_else(|| (!is_set).then(|| "Choose At most to type a time".to_owned()));
            let mut typed = self.stretch.or(kept).unwrap_or(STRETCH_FIRST).get();
            let range = f64::from(STRETCH_MIN.get())..=f64::from(STRETCH_MAX.get());
            let edited = number(ui, &mut typed, ("ms", about), range, off);
            if edited != Edited::No {
                self.stretch = Some(Millis::new(typed));
            }
            if edited == Edited::Done {
                wanted = Some(self.stretch.take());
            }
        });
        if let Some(stretch) = wanted {
            let kept = bus.change_file(|file| file.stretch_timeout = stretch);
            self.set_up_again(bus, seen, kept);
        }
    }

    /// Gives a bus that is on the settings that were just kept.
    fn set_up_again(&mut self, bus: &TileBus, seen: &Seen, kept: Result<(), NotNow>) {
        let is_kept = kept.is_ok();
        self.kept(kept);
        if is_kept && seen.is_turned_on() {
            self.start(bus, seen, (Step::Configure, Step::Configure));
        }
    }

    fn scan_button(&mut self, ui: &mut Ui, bus: &TileBus, seen: &Seen) {
        let scan = if matches!(seen.state, BusState::Stuck { .. }) {
            "Scan again"
        } else {
            "Scan"
        };
        let about = "Reads one byte at each address from 0x08 to 0x77. A few chips act on a read, for example by clearing a flag.";
        if ui.add(ActionButton::new(scan, about).disabled_because(needs_on(seen))).clicked() {
            self.start(bus, seen, (Step::Scan, Step::Scan));
        }
    }

    fn off_button(&mut self, ui: &mut Ui, bus: &TileBus, seen: &Seen) {
        let about = "Releases the pins, so that the UART, SWD or GPIO can have them. Timers of this bus stop.";
        if ui.add(ActionButton::new("Turn off", about).disabled_because(needs_on(seen))).clicked() {
            self.start(bus, seen, (Step::Off, Step::Off));
        }
    }

    /// Turn on, until the bus is, and Free the bus.
    fn buttons(&mut self, ui: &mut Ui, bus: &TileBus, seen: &Seen) {
        let is_held = matches!(seen.state, BusState::Held { .. }) && seen.pins.is_some();
        let (label, first) = if is_held {
            ("Let go and turn on", Step::LetGo)
        } else {
            ("Turn on and scan", Step::Level)
        };
        control_row(ui, |ui| {
            if !seen.is_turned_on() {
                let turn_on = ActionButton::new(label, turn_on_about(seen)).primary().disabled_because(turn_on_off(seen));
                if ui.add(turn_on).clicked() {
                    self.start(bus, seen, (first, Step::Scan));
                }
            }
            if let BusState::Off { takes_from: Some(by) } = &seen.state {
                let takes = ui.muted_label(format!("Takes H1 and H2. {by}: it loses them."));
                Tip::new("Whose pins it takes")
                    .text("The dongle gives the header's pins to the bus without asking.")
                    .show(takes);
            }
            let about = "Sends up to 9 clock pulses and a stop. The dongle never does this by itself.";
            if ui.add(ActionButton::new("Free the bus", about).disabled_because(free_off(seen))).clicked() {
                self.start(bus, seen, (Step::Free, Step::Free));
            }
        });
    }

    /// The step at work, or why the last click stopped, and a file that is not kept.
    fn outcome(&self, ui: &mut Ui, bus: &TileBus) {
        if let Some(run) = &self.run {
            hint(ui, format!("At work: {}.", run.at()));
        }
        if let Some(why) = &self.stopped {
            notice(ui, Tone::Warn, why.clone());
        }
        if let Some(why) = bus.file_failure() {
            notice(ui, Tone::Warn, format!("The settings of this bus are not kept: {why}."));
        }
    }
}

/// How a bus that is on is set up, in one line; its speed stands above.
fn set_up(bus: &TileBus, seen: &Seen) -> String {
    let pullups = if seen.is_pulled && seen.no_pullups.is_none() {
        "Pull-ups in the dongle"
    } else {
        "Pull-ups on my board"
    };
    let stretch = match bus.file().and_then(|file| file.stretch_timeout) {
        None => "the device's own".to_owned(),
        Some(time) => format!("at most {} ms", time.get()),
    };
    format!("{pullups}, stretch {stretch}")
}

/// What a person did to a number in a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edited {
    No,
    /// They still drag it.
    Going,
    Done,
}

/// A field for the whole number `typed` of the unit and the meaning `of`.
fn number(ui: &mut Ui, typed: &mut u32, of: (&str, &str), range: RangeInclusive<f64>, off: Option<String>) -> Edited {
    let (unit, about) = of;
    let field = ScalarField::new(typed)
        .id_salt(("sw_i2c_ui.number", unit))
        .unit(unit)
        .range(range)
        .width(NUMBER_WIDTH);
    let shown = ui.add(field.tooltip(about).disabled_because(off));
    if shown.drag_stopped() || (shown.changed() && !shown.dragged()) {
        Edited::Done
    } else if shown.changed() {
        Edited::Going
    } else {
        Edited::No
    }
}

/// `speed` in whole kilohertz.
fn kilohertz(speed: Hz<u32>) -> u32 {
    let whole = Hertz::base(speed.get()).to_in(Prefix::Kilo, Rounding::NearestEven, Overflow::Saturate);
    // a saturating conversion of a number that is there always gives one
    whole.unwrap_or_default()
}

/// Names what keeps the bus from being used, and the step that helps.
fn cause(ui: &mut Ui, seen: &Seen) {
    match cause_text(&seen.state, seen.which()) {
        Some(text) => notice(ui, Tone::Warn, text),
        None if matches!(seen.state, BusState::Off { .. }) => hint(ui, "The bus is off. Nothing is sent before you click."),
        None => return,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speed_reads_in_kilohertz() {
        assert_eq!(speed_text(SPEED_PRESET), "100 kHz");
        assert_eq!(speed_text(Hz::new(97_656)), "97.7 kHz");
        assert_eq!(kilohertz(SPEED_MAX), 400);
    }
}
