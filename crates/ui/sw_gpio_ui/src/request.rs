//! What the person can ask of a pin, and the names the requests go under.

use sw_gpio::bank::PinIndex;
use ww_gpio::{Level, Mode, Pull, Speed};

/// The names of one line's requests: a control asks after its own, so a refusal shows where it was asked.
#[derive(Debug)]
struct Names {
    mode: &'static str,
    pull: &'static str,
    drive: &'static str,
    speed: &'static str,
}

/// [Names] for each of the given lines.
macro_rules! names {
    ($($line:literal)*) => {
        [$(Names {
            mode: concat!("gpio.mode.", $line),
            pull: concat!("gpio.pull.", $line),
            drive: concat!("gpio.drive.", $line),
            speed: concat!("gpio.speed.", $line),
        }),*]
    };
}

/// The names for every line of the table.
static NAMES: [Names; sw_gpio::bank::PINS_MAX] =
    names!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31);

/// What the person asked for: `set` for the pin `pin`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ask {
    pub pin: PinIndex,
    /// The pin's line in the table.
    pub line: usize,
    /// The pin's name, for the text of the answer.
    pub name: String,
    pub set: Set,
}

/// What a pin is set to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Set {
    Mode(Mode),
    Pull(Pull),
    Drive(Level),
    Speed(Speed),
}

/// Which control of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    Mode,
    Pull,
    Drive,
    Speed,
}

/// The name of the request `control` of `line` sends; `None` past the last line a table has.
pub(crate) fn request(line: usize, control: Control) -> Option<&'static str> {
    let names = NAMES.get(line)?;
    Some(match control {
        Control::Mode => names.mode,
        Control::Pull => names.pull,
        Control::Drive => names.drive,
        Control::Speed => names.speed,
    })
}

impl Ask {
    /// The name its request goes under.
    pub fn request(&self) -> Option<&'static str> {
        let control = match self.set {
            Set::Mode(_) => Control::Mode,
            Set::Pull(_) => Control::Pull,
            Set::Drive(_) => Control::Drive,
            Set::Speed(_) => Control::Speed,
        };
        request(self.line, control)
    }

    /// What it did, once the device has answered.
    pub fn done(&self) -> String {
        let name = &self.name;
        match self.set {
            Set::Mode(mode) => format!("{name} is {}.", mode_words(mode)),
            Set::Pull(Pull::None) => format!("{name} has no pull."),
            Set::Pull(Pull::Up) => format!("{name} is pulled up."),
            Set::Pull(Pull::Down) => format!("{name} is pulled down."),
            Set::Pull(Pull::Custom(_)) => format!("{name} has another pull."),
            Set::Drive(Level::High) => format!("{name} is set to 1."),
            Set::Drive(Level::Low) => format!("{name} is set to 0."),
            Set::Speed(_) => format!("{name} has another edge speed."),
        }
    }
}

/// `mode` in a sentence.
fn mode_words(mode: Mode) -> &'static str {
    match mode {
        Mode::Analog | Mode::HighZ => "off",
        Mode::Input => "an input",
        Mode::PushPullOutput => "an output",
        Mode::OpenDrainOutput => "an open drain output",
        Mode::Custom(_) => "in another mode",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_control_of_every_line_has_a_request_of_its_own() {
        let controls = [Control::Mode, Control::Pull, Control::Drive, Control::Speed];
        let lines = 0..sw_gpio::bank::PINS_MAX;
        let all: BTreeSet<_> = lines.flat_map(|line| controls.map(|control| request(line, control))).collect();
        assert_eq!(all.len(), 4 * sw_gpio::bank::PINS_MAX);
        assert!(!all.contains(&None), "a line has no name");
        assert_eq!(request(sw_gpio::bank::PINS_MAX, Control::Mode), None);
    }
}
