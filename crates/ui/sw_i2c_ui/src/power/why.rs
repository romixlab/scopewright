//! What the rows of [Power](super::Power) are drawn from, and in words why a control is off and what helps.

use super::is_turned_on;
use super::run::{held_at, is_near, too_high};
use crate::state::{BusPins, BusState};
use sw_portwright::pins::Pins;
use ww_si::Volt;

/// What the rows are drawn from, taken once in a frame.
#[derive(Clone)]
pub(super) struct Seen {
    pub(super) state: BusState,
    pub(super) pins: Option<(Pins, BusPins)>,
    /// The level the bus gets: the chosen one, else the one it has.
    pub(super) level: Option<Volt>,
    /// Why nothing can be changed at all: the device is away or not read, or steps are at work.
    pub(super) off: Option<String>,
    /// Why the pull-ups cannot be switched from here.
    pub(super) no_pullups: Option<String>,
    /// Whether the pull-ups in the device are wanted.
    pub(super) is_pulled: bool,
}

impl Seen {
    pub(super) fn is_turned_on(&self) -> bool {
        is_turned_on(&self.state)
    }

    pub(super) fn which(&self) -> Option<BusPins> {
        self.pins.as_ref().map(|(_, which)| *which)
    }

    /// Why the pull-ups to a VIO of `level` are refused.
    pub(super) fn too_high(&self, level: Option<Volt>) -> Option<String> {
        let (pins, _) = self.pins.as_ref().filter(|(_, which)| *which == BusPins::Sbu)?;
        too_high(pins, level)
    }
}

/// Why `level` cannot be chosen.
pub(super) fn level_off(seen: &Seen, pins: &Pins, level: Volt) -> Option<String> {
    if let Some(why) = &seen.off {
        return Some(why.clone());
    }
    let is_made = pins.vio_range.as_ref().is_none_or(|range| {
        let is_inside = range.min.to_f64() <= level.to_f64() && level.to_f64() <= range.max.to_f64();
        is_inside || is_near(&range.min, &level) || is_near(&range.max, &level)
    });
    if !is_made {
        return Some("This board does not make this level".to_owned());
    }
    // the pull-ups are on already, and VIO follows at once
    let is_pulled = seen.is_turned_on() && pins.pullups == Some(true);
    seen.too_high(Some(level)).filter(|_| is_pulled)
}

/// Why the board's level cannot be measured now.
pub(super) fn measure_off(seen: &Seen, pins: &Pins) -> Option<String> {
    if let Some(why) = &seen.off {
        return Some(why.clone());
    }
    if seen.which() == Some(BusPins::Header) {
        return Some("The dongle measures the lines of the plug only, not those of the header".to_owned());
    }
    if pins.vio_range.as_ref().is_some_and(|range| is_near(&range.min, &range.max)) {
        return Some("VIO is fixed on this board".to_owned());
    }
    match &seen.state {
        BusState::Held { by } => Some(format!("{by}. Let go of the pins first")),
        BusState::On { .. } | BusState::Stuck { .. } => Some("The bus has the lines: turn it off first".to_owned()),
        _ => None,
    }
}

/// What the pull-ups in the device are.
pub(super) fn pullups_about(seen: &Seen) -> String {
    let about = "Two resistors of 2.2 kΩ in the dongle, from the lines to VIO. Leave them off when your board has its own, or runs \
        at another voltage.";
    let is_measured = seen
        .pins
        .as_ref()
        .and_then(|(pins, _)| pins.target.as_ref())
        .is_some_and(|target| held_at(target).is_some());
    if is_measured {
        about.to_owned()
    } else {
        format!("{about} What your board holds the lines at is not known: Measure tells.")
    }
}

/// What a click on the main button does.
pub(super) fn turn_on_about(seen: &Seen) -> String {
    let pins = match seen.which() {
        Some(BusPins::Sbu) => "Takes SBU1 and SBU2, turns",
        Some(BusPins::Header) => "Takes H1 and H2, turns",
        None => "Turns",
    };
    let about = format!("{pins} the bus on and reads one byte at each address.");
    match &seen.state {
        BusState::Held { by } if seen.pins.is_some() => format!("{by}: that ends. {about}"),
        _ => about,
    }
}

/// Why the bus cannot be turned on by the main button.
pub(super) fn turn_on_off(seen: &Seen) -> Option<String> {
    if let Some(why) = &seen.off {
        return Some(why.clone());
    }
    if seen.is_turned_on() {
        return Some("The bus is on".to_owned());
    }
    if seen.pins.is_some() && seen.level.is_none() {
        return Some("Choose the level of the lines first".to_owned());
    }
    seen.too_high(seen.level).filter(|_| seen.is_pulled)
}

/// Why what needs a bus that is on cannot be used.
pub(super) fn needs_on(seen: &Seen) -> Option<String> {
    seen.off.clone().or_else(|| seen.state.why_not().filter(|_| !seen.is_turned_on()))
}

/// Why clock pulses are not offered.
pub(super) fn free_off(seen: &Seen) -> Option<String> {
    needs_on(seen).or_else(|| match &seen.state {
        BusState::Stuck { scl_low: true, sda_low: true } if seen.which() == Some(BusPins::Header) => {
            Some("Clock pulses do not help: the header's lines have no pull-ups".to_owned())
        }
        BusState::Stuck { .. } => None,
        _ => Some("No line is held low".to_owned()),
    })
}

/// What keeps a bus from being used and the step that helps; `None` for one that is on or can be turned on.
pub(super) fn cause_text(state: &BusState, which: Option<BusPins>) -> Option<String> {
    Some(match (state, which) {
        (BusState::Reading | BusState::Off { .. } | BusState::On { .. }, _) => return None,
        (BusState::Away { why }, _) => {
            format!(
                "{}. The bus comes back with the device. What was read stays, greyed, until then.",
                why.trim_end_matches('.')
            )
        }
        (BusState::Held { by }, Some(_)) => format!("{by}. \"Let go and turn on\" ends that and takes the pins."),
        (BusState::Held { by }, None) => format!("{by}. End that first, then turn the bus on."),
        (BusState::NoLevel, Some(_)) => "The lines have no level: VIO is off. Choose the level of your board, or measure it.".to_owned(),
        (BusState::NoLevel, None) => "The lines have no level. Give the device one, then turn the bus on.".to_owned(),
        (BusState::Stuck { scl_low: true, sda_low: true }, Some(BusPins::Header)) => {
            "SCL and SDA are both low. The header has no pull-ups of its own. Fit a resistor of 2.2 to 4.7 kΩ from H1 to VIO and \
             one from H2 to VIO, then scan again."
                .to_owned()
        }
        (BusState::Stuck { scl_low: true, sda_low: true }, _) => {
            "SCL and SDA are held low. Most often no pull-ups are on: switch on those in the dongle, or check your board's. \
             \"Free the bus\" helps against a chip that is stuck."
                .to_owned()
        }
        (BusState::Stuck { .. }, _) => {
            let line = state.why_not().unwrap_or_default();
            format!("{line}. \"Free the bus\" helps against a chip that is stuck in the middle of a byte, not against a short.")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH_LOW: BusState = BusState::Stuck { scl_low: true, sda_low: true };

    fn seen(state: BusState, which: BusPins) -> Seen {
        Seen {
            state,
            pins: Some((Pins::default(), which)),
            level: Some(Volt::milli(3_300)),
            off: None,
            no_pullups: None,
            is_pulled: false,
        }
    }

    #[test]
    fn a_header_with_both_lines_low_asks_for_resistors() {
        let text = cause_text(&BOTH_LOW, Some(BusPins::Header)).expect("a cause");
        assert!(text.contains("no pull-ups of its own") && text.contains("H1") && text.contains("H2"), "{text}");
        let header = seen(BOTH_LOW, BusPins::Header);
        assert!(free_off(&header).is_some_and(|why| why.contains("no pull-ups")), "pulses do not help");
        assert_eq!(needs_on(&header), None, "scan again");
        assert_eq!(free_off(&seen(BOTH_LOW, BusPins::Sbu)), None);
    }

    #[test]
    fn a_bus_that_can_be_used_has_no_cause() {
        assert_eq!(cause_text(&BusState::On { config: None }, Some(BusPins::Sbu)), None);
        assert_eq!(cause_text(&BusState::Off { takes_from: None }, None), None);
    }

    #[test]
    fn the_button_waits_for_a_level_only_where_there_is_one_to_choose() {
        let off = || BusState::Off { takes_from: None };
        let unset = Seen { level: None, ..seen(off(), BusPins::Sbu) };
        assert_eq!(turn_on_off(&unset).as_deref(), Some("Choose the level of the lines first"));
        assert_eq!(turn_on_off(&seen(off(), BusPins::Sbu)), None);
        assert_eq!(turn_on_off(&Seen { pins: None, level: None, ..seen(off(), BusPins::Sbu) }), None);
    }
}
