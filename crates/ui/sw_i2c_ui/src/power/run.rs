//! What a click on a button of the bus does, step by step: one call after the other, stopped at the first refusal.
//! The steps done before it stay as they are.

use crate::bus::{Answered, Ticket, TileBus};
use crate::state::{BusPins, BusState};
use portwright_api::{TargetLevel, TargetState, VioError};
use std::fmt;
use sw_device_panels::DevicePanel;
use sw_i2c::control::{self, BusAnswer, BusRequest, FREE_PULSES};
use sw_panels::Failed;
use sw_portwright::pins::{Pins, found};
use sw_portwright::words;
use wire_weaver::call::ErrorKind;
use ww_i2c::I2cError;
use ww_si::units::Item;
use ww_si::ww_numeric::NumericValue;
use ww_si::{Count, Hz, Millis, Prefix, Volt};

/// The requests to the pins, by the names their answers are found with.
const VIO: &str = "vio.level";
const SETTLED: &str = "vio.level.settled";
const DETECT: &str = "vio.detect";
const LOOK: &str = "sbu.pullups.look";
const RELEASE: &str = "sbu.release";
const RELEASE_IO: &str = "header.release_io";
/// All of them: a run waits for those a stopped one left on their way.
const REQUESTS: [&str; 6] = [VIO, SETTLED, DETECT, LOOK, RELEASE, RELEASE_IO];

/// What the level's read answers while the level is still on its way.
const ON_ITS_WAY: &str = "The level is on its way.";
/// How near two levels are to count as the same: the dongle rounds a level to its own steps.
const NEAR: Volt = millivolts(20);
/// The lowest voltage of a line that something holds high.
const HELD_MIN: Volt = millivolts(300);
/// How many times the level is read until it is there. The dongle needs some milliseconds, a read at least a frame.
const LOOKS_MAX: Count<Item, u16> = Count::new(200);

/// Whole millivolts, as a constant.
pub(super) const fn millivolts(whole: u32) -> Volt {
    Volt::from_parts(Prefix::Milli, NumericValue::U32(whole))
}

/// One step of what a click does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// Who has the pins lets go of them.
    LetGo,
    /// The level is set.
    Level,
    /// The level gets there.
    Settle,
    /// The device's own pull-ups are switched.
    Pullups,
    /// The bus is turned on, or its settings change.
    Configure,
    /// The bus is scanned.
    Scan,
    /// Clock pulses free a chip that holds the data line.
    Free,
    /// The bus is turned off.
    Off,
    /// The level the board holds the lines at is measured and taken.
    Measure,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::LetGo => "letting go of the pins",
            Self::Level => "setting the level",
            Self::Settle => "waiting for the level",
            Self::Pullups => "switching the pull-ups",
            Self::Configure => "setting up the bus",
            Self::Scan => "scanning",
            Self::Free => "freeing the bus",
            Self::Off => "turning the bus off",
            Self::Measure => "measuring the level",
        })
    }
}

impl Step {
    /// The step after it when the bus is turned on; none after the last one and after those that stand alone.
    const fn next(self) -> Option<Self> {
        Some(match self {
            Self::LetGo => Self::Level,
            Self::Level => Self::Settle,
            Self::Settle => Self::Pullups,
            Self::Pullups => Self::Configure,
            Self::Configure => Self::Scan,
            Self::Scan | Self::Free | Self::Off | Self::Measure => return None,
        })
    }
}

/// What the bus is to be like.
#[derive(Debug, Clone, Copy)]
pub(super) struct Wanted {
    /// The level; `None` on a device whose level is not set from here.
    pub(super) level: Option<Volt>,
    /// Whether the device's own pull-ups are on; `None` on a bus without any.
    pub(super) pullups: Option<bool>,
    /// The clock.
    pub(super) speed: Hz<u32>,
    /// How long a chip may hold the clock low; `None` for the device's own time.
    pub(super) stretch: Option<Millis<u32>>,
}

/// What the step at work waits for.
#[derive(Debug, Clone, Copy)]
enum Waits {
    /// Nothing: it was not started.
    Nothing,
    /// The answer of the bus.
    Bus(Ticket),
    /// The answer of the pins to the request of this name.
    Pins(&'static str),
}

/// What a step came to in a frame.
enum Came {
    Waiting(Waits),
    Done,
    Refused(String),
}

/// What a run came to in a frame.
#[derive(Debug)]
pub(super) enum Progress {
    /// It goes on.
    Goes,
    /// Every step was done.
    Ended,
    /// This step was refused, for this reason; none after it was sent.
    Stopped(Step, String),
}

/// The steps of one click.
#[derive(Debug)]
pub(super) struct Run {
    at: Step,
    last: Step,
    wanted: Wanted,
    waits: Waits,
    /// How many times the level was read.
    looks: Count<Item, u16>,
}

impl Run {
    /// The steps from `first` to `last`.
    pub(super) const fn new((first, last): (Step, Step), wanted: Wanted) -> Self {
        Self {
            at: first,
            last,
            wanted,
            waits: Waits::Nothing,
            looks: Count::new(0),
        }
    }

    /// The step at work.
    pub(super) const fn at(&self) -> Step {
        self.at
    }

    /// Takes the answer of the step at work and starts the next one. Once in each frame: an answer is there in one only.
    pub(super) fn go_on(&mut self, bus: &mut TileBus) -> Progress {
        if let BusState::Away { why } = bus.state() {
            self.stop(bus);
            return Progress::Stopped(self.at, why);
        }
        loop {
            let came = match self.waits {
                Waits::Nothing => self.start(bus),
                Waits::Bus(ticket) => of_bus(bus, ticket),
                Waits::Pins(request) => self.of_pins(bus, request),
            };
            match came {
                Came::Waiting(waits) => {
                    self.waits = waits;
                    return Progress::Goes;
                }
                Came::Refused(why) => return Progress::Stopped(self.at, why),
                Came::Done => {}
            }
            if matches!(self.at, Step::Pullups | Step::Configure) {
                look_again(bus);
            }
            match self.at.next().filter(|_| self.at != self.last) {
                Some(next) => (self.at, self.waits) = (next, Waits::Nothing),
                None => return Progress::Ended,
            }
        }
    }

    /// Leaves it at the step it is at: a request that was not sent is taken back.
    pub(super) fn stop(&self, bus: &mut TileBus) {
        if let Waits::Bus(ticket) = self.waits {
            // one that was sent goes to its end, and its answer is not waited for
            let _was_waiting = bus.take_back(ticket);
        }
    }

    /// Asks for what the step at work does.
    fn start(&mut self, bus: &mut TileBus) -> Came {
        match self.at {
            Step::LetGo | Step::Level | Step::Settle | Step::Measure => self.start_pins(bus),
            Step::Pullups => self.start_pullups(bus),
            Step::Configure => ask(bus, BusRequest::Configure(control::on(self.wanted.speed, self.wanted.stretch))),
            Step::Scan => ask(bus, BusRequest::Scan),
            Step::Free => ask(bus, BusRequest::Free(FREE_PULSES)),
            Step::Off => ask(bus, BusRequest::Configure(control::off())),
        }
    }

    fn start_pins(&self, bus: &mut TileBus) -> Came {
        let Some((pins, which)) = bus.pins() else {
            return match self.at {
                Step::Level | Step::Settle => Came::Done,
                _ => Came::Refused("The device has no pins that can be asked for it".to_owned()),
            };
        };
        if REQUESTS.iter().any(|request| pins.is_waiting(request)) {
            return Came::Waiting(Waits::Nothing);
        }
        let request = match (self.at, self.wanted.level) {
            (Step::LetGo, _) => let_go(pins, which),
            (Step::Measure, _) => measure(pins),
            (_, None) => return Came::Done,
            (Step::Level, Some(level)) if pins.model().vio.as_ref().is_some_and(|now| is_near(now, &level)) => return Came::Done,
            (Step::Level, Some(level)) => set_level(pins, level),
            (_, Some(level)) => settle(pins, level),
        };
        Came::Waiting(Waits::Pins(request))
    }

    fn start_pullups(&self, bus: &mut TileBus) -> Came {
        let Some(is_on) = self.wanted.pullups else {
            return Came::Done;
        };
        // the level may have been measured since the click
        let pins = bus.pins().filter(|(_, which)| is_on && *which == BusPins::Sbu);
        if let Some(why) = pins.and_then(|(pins, _)| too_high(pins.model(), self.wanted.level)) {
            return Came::Refused(why);
        }
        ask(bus, BusRequest::SetPullups(is_on))
    }

    /// Reads the level once more, unless it had its time.
    fn look_at_level_again(&mut self, bus: &mut TileBus) -> Came {
        self.looks = self.looks.saturating_add(Count::new(1));
        if self.looks >= LOOKS_MAX {
            return Came::Refused("VIO does not get to the level".to_owned());
        }
        self.start(bus)
    }

    /// The answer of the pins to `request`, once it came.
    fn of_pins(&mut self, bus: &mut TileBus, request: &'static str) -> Came {
        let Some((pins, _)) = bus.pins() else {
            return Came::Refused("The device is another one now".to_owned());
        };
        if pins.is_waiting(request) {
            return Came::Waiting(Waits::Pins(request));
        }
        match pins.last() {
            Some(Err(why)) => Came::Refused(why.clone()),
            Some(Ok(said)) if said == ON_ITS_WAY => self.look_at_level_again(bus),
            Some(Ok(_)) => Came::Done,
            None => Came::Refused("No answer came".to_owned()),
        }
    }
}

fn ask(bus: &mut TileBus, request: BusRequest) -> Came {
    match bus.ask(request) {
        Ok(ticket) => Came::Waiting(Waits::Bus(ticket)),
        Err(why) => Came::Refused(why.to_string()),
    }
}

/// The answer of the bus to the request `ticket`, once it came.
fn of_bus(bus: &TileBus, ticket: Ticket) -> Came {
    match bus.answer(ticket).map(refused) {
        None => Came::Waiting(Waits::Bus(ticket)),
        Some(None) => Came::Done,
        Some(Some(why)) => Came::Refused(why),
    }
}

/// Why the request `answered` was not done; `None` when it was.
pub(super) fn refused(answered: &Answered) -> Option<String> {
    match &answered.answer {
        Ok(BusAnswer::Refused(why)) => Some(refusal(why)),
        Ok(_) => None,
        Err(why) => Some(why.text.clone()),
    }
}

/// The refusal `why` of the bus, in the words its state is told with.
fn refusal(why: &I2cError) -> String {
    let stuck = match why {
        I2cError::BusStuck { scl_low, sda_low } => BusState::Stuck { scl_low: *scl_low, sda_low: *sda_low }.why_not(),
        _ => None,
    };
    stuck.unwrap_or_else(|| why.to_string())
}

fn let_go(pins: &mut DevicePanel<Pins>, which: BusPins) -> &'static str {
    let name = match which {
        BusPins::Sbu => RELEASE,
        BusPins::Header => RELEASE_IO,
    };
    pins.send(name, move |device| async move {
        device.call::<_, ()>(name, &()).await.map_err(words::told_plain)?;
        Ok::<_, Failed>("The pins are free.".to_owned())
    });
    name
}

fn measure(pins: &mut DevicePanel<Pins>) -> &'static str {
    pins.send(DETECT, |device| async move {
        let target = device.ask::<_, TargetLevel, VioError>(DETECT, &()).await.map_err(words::told)?;
        Ok::<_, Failed>(found(&target))
    });
    DETECT
}

fn set_level(pins: &mut DevicePanel<Pins>, level: Volt) -> &'static str {
    pins.send(VIO, move |device| async move {
        device.write::<_, VioError>(VIO, &level).await.map_err(words::told)?;
        Ok::<_, Failed>(format!("VIO goes to {}.", volts(&level)))
    });
    VIO
}

/// Reads whether VIO is at `level`: the dongle answers that it is busy until it is, and why when it does not get there.
fn settle(pins: &mut DevicePanel<Pins>, level: Volt) -> &'static str {
    pins.send(SETTLED, move |device| async move {
        Ok::<_, Failed>(match device.read::<Volt>(VIO).await {
            Ok(now) if is_near(&now, &level) => format!("VIO is {}.", volts(&now)),
            Ok(_) => ON_ITS_WAY.to_owned(),
            Err(why) if why.kind() == ErrorKind::Overloaded => ON_ITS_WAY.to_owned(),
            Err(why) => return Err(words::told_plain(why).into()),
        })
    });
    SETTLED
}

/// Reads the pull-ups of the pins again: they cannot be followed, and a request to the bus does not tell the pins.
pub(super) fn look_again(bus: &mut TileBus) {
    if let Some((pins, _)) = bus.pins() {
        // what is read once is read again after every request
        pins.send(LOOK, |_device| async { Ok::<_, Failed>(String::new()) });
    }
}

/// `level` as the tile writes it.
pub(crate) fn volts(level: &Volt) -> String {
    format!("{:.2} V", level.to_f64())
}

/// Whether two levels are the same but for the dongle's rounding.
pub(super) fn is_near(a: &Volt, b: &Volt) -> bool {
    (a.to_f64() - b.to_f64()).abs() < NEAR.to_f64()
}

/// The level the board was measured to hold the plug's lines at; `None` where no measurement says one. For lines at two
/// levels, or at an unusual one, it is the lower one that something holds.
pub(super) fn held_at(target: &TargetLevel) -> Option<Volt> {
    match target.state {
        TargetState::Found | TargetState::BelowVio => target.level,
        TargetState::Unusual | TargetState::Differ => {
            let held = [target.sbu1, target.sbu2].into_iter().filter(|line| line.to_f64() >= HELD_MIN.to_f64());
            held.min_by(|a, b| a.to_f64().total_cmp(&b.to_f64()))
        }
        _ => None,
    }
}

/// Why pull-ups to a VIO of `level` are refused: the board was measured to hold its lines lower.
pub(super) fn too_high(pins: &Pins, level: Option<Volt>) -> Option<String> {
    let (level, board) = (level?, held_at(pins.target.as_ref()?)?);
    let is_higher = level.to_f64() > board.to_f64() && !is_near(&level, &board);
    is_higher.then(|| {
        let (level, board) = (volts(&level), volts(&board));
        format!("Your board holds the lines at {board} and VIO is {level}: the pull-ups would feed current into it. Choose the board's level, or measure again")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(state: TargetState, level: Option<u16>, lines: [u16; 2]) -> TargetLevel {
        let [sbu1, sbu2] = lines.map(Volt::milli);
        TargetLevel { state, level: level.map(Volt::milli), sbu1, sbu2 }
    }

    fn refused_at(target: TargetLevel, level: u16) -> Option<String> {
        too_high(&Pins { target: Some(target), ..Pins::default() }, Some(Volt::milli(level)))
    }

    #[test]
    fn turning_on_goes_through_every_step_in_order() {
        let steps: Vec<_> = std::iter::successors(Some(Step::LetGo), |step| step.next()).collect();
        assert_eq!(steps, [Step::LetGo, Step::Level, Step::Settle, Step::Pullups, Step::Configure, Step::Scan]);
        for alone in [Step::Free, Step::Off, Step::Measure] {
            assert_eq!(alone.next(), None, "{alone}");
        }
    }

    #[test]
    fn pull_ups_above_the_measured_level_are_refused_with_both_voltages() {
        let why = refused_at(target(TargetState::Found, Some(1_800), [1_800, 1_800]), 3_300).expect("refused");
        assert!(why.contains("1.80 V") && why.contains("3.30 V"), "{why}");
        assert_eq!(refused_at(target(TargetState::Found, Some(1_800), [1_800, 1_800]), 1_800), None);
        assert_eq!(refused_at(target(TargetState::Found, Some(3_300), [3_300, 3_300]), 1_800), None);
    }

    #[test]
    fn the_lower_of_two_held_lines_counts() {
        let why = refused_at(target(TargetState::Differ, None, [3_300, 1_800]), 3_300).expect("refused");
        assert!(why.contains("1.80 V"), "{why}");
        assert_eq!(refused_at(target(TargetState::Unusual, None, [0, 0]), 3_300), None, "nothing holds a line");
    }

    #[test]
    fn a_level_that_was_not_measured_refuses_nothing() {
        assert_eq!(too_high(&Pins::default(), Some(Volt::milli(3_300))), None);
        assert_eq!(refused_at(target(TargetState::NotMeasured, None, [0, 0]), 3_300), None);
        assert_eq!(refused_at(target(TargetState::Silent, None, [0, 0]), 3_300), None);
    }

    #[test]
    fn a_stuck_bus_is_refused_in_the_words_of_its_state() {
        assert_eq!(refusal(&I2cError::BusStuck { scl_low: false, sda_low: true }), "SDA is held low");
        assert!(!refusal(&I2cError::Arbitration).is_empty());
    }
}
