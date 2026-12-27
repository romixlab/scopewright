//! Where a bus stands, as one type: what every piece of the tile reads to know what can be done and why not.

use portwright_api::Cause;
use sw_portwright::pins::Pins;
use sw_portwright::words;
use ww_i2c::{I2cConfig, I2cLinesState, I2cMode};

/// Where a bus stands.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum BusState {
    /// The device was not read yet.
    #[default]
    Reading,
    /// The device cannot be asked, for this reason. What was read stays.
    Away {
        /// Why, as a sentence.
        why: String,
    },
    /// Something else has the pins, and the bus cannot be turned on before it lets go.
    Held {
        /// Who, as a sentence: "In use by an SWD session".
        by: String,
    },
    /// The signal level is off, so the bus cannot be turned on.
    NoLevel,
    /// The bus is off and can be turned on. The levels of its lines are not known.
    Off {
        /// Whose pins it takes when it is turned on, as a sentence; the device does it without a refusal.
        takes_from: Option<String>,
    },
    /// The bus is on, and a line is held low.
    Stuck {
        /// The clock is low.
        scl_low: bool,
        /// The data line is low.
        sda_low: bool,
    },
    /// The bus is on and can send.
    On {
        /// The settings the device last answered a configure of this tile with; `None` when something else turned it on.
        config: Option<I2cConfig>,
    },
}

impl BusState {
    /// Whether a transaction can be sent.
    pub const fn is_on(&self) -> bool {
        matches!(self, Self::On { .. })
    }

    /// Why nothing can be sent, as the tooltip of a control says it; `None` when it can.
    pub fn why_not(&self) -> Option<String> {
        Some(match self {
            Self::On { .. } => return None,
            Self::Reading => "The bus is not read yet".to_owned(),
            Self::Away { why } => why.clone(),
            Self::Held { by } => by.clone(),
            Self::NoLevel => "The signal level is off".to_owned(),
            Self::Off { .. } => "The bus is off".to_owned(),
            Self::Stuck { scl_low: true, sda_low: true } => "SCL and SDA are held low".to_owned(),
            Self::Stuck { scl_low: true, .. } => "SCL is held low".to_owned(),
            Self::Stuck { .. } => "SDA is held low".to_owned(),
        })
    }
}

/// Which of the dongle's pins a bus uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusPins {
    /// The SBU lines of the plug: `i2c[0]`. Who has them must let go first.
    Sbu,
    /// H1 and H2 of the header: `i2c[1]`. The bus takes them from who has them.
    Header,
}

impl BusPins {
    /// The pins of the bus at `path` of a Portwright.
    pub fn of(path: &str) -> Option<Self> {
        match path {
            "i2c[0]" => Some(Self::Sbu),
            "i2c[1]" => Some(Self::Header),
            _ => None,
        }
    }
}

/// Why the bus refused the last request, where it says something of its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// It is off.
    Off,
    /// Something else has the pins; the text says who.
    Held(String),
    /// There is no signal level.
    NoLevel,
}

/// What is known of a bus that its state is made of.
#[derive(Debug, Clone, Default)]
pub(crate) struct Facts {
    /// `None` until the device was reached; the reason when it cannot be asked.
    pub(crate) reached: Option<Result<(), String>>,
    /// The settings the device last answered a configure with.
    pub(crate) config: Option<I2cConfig>,
    /// The lines as last read. Both read low while a bus is off.
    pub(crate) lines: Option<I2cLinesState>,
    /// Why the last request was refused; `None` once one was done.
    pub(crate) refused: Option<Refused>,
}

/// What the dongle's pins say of the bus that uses them.
#[derive(Debug, Clone, Default, PartialEq)]
struct PinFacts {
    /// Whether the bus has them.
    is_ours: Option<bool>,
    /// Who else has them, as a sentence.
    holder: Option<String>,
    /// Whether the signal level is off.
    is_level_off: bool,
}

impl PinFacts {
    fn of(pins: &Pins, which: BusPins) -> Self {
        let (is_known, cause) = match which {
            BusPins::Sbu => (pins.sbu.is_some(), pins.sbu_holder()),
            BusPins::Header => (pins.header.is_some(), pins.header_holder()),
        };
        let is_ours = cause.as_ref().is_some_and(is_i2c);
        Self {
            is_ours: is_known.then_some(is_ours),
            holder: cause.filter(|_| !is_ours).map(|cause| words::held(&cause)),
            is_level_off: pins.vio.as_ref().is_some_and(|level| level.to_f64() <= 0.0),
        }
    }
}

/// Whether the I2C of these pins is what holds them.
const fn is_i2c(cause: &Cause) -> bool {
    use portwright_api::Holder;
    matches!(cause, Cause::Holder(Holder::SbuI2c | Holder::HeaderI2c))
}

impl Facts {
    /// The state of the bus, with what the `pins` of a Portwright say where it is one.
    pub(crate) fn state(&self, pins: Option<(&Pins, BusPins)>) -> BusState {
        match &self.reached {
            None => return BusState::Reading,
            Some(Err(why)) => return BusState::Away { why: why.clone() },
            Some(Ok(())) => {}
        }
        let of_pins = pins.map(|(pins, which)| PinFacts::of(pins, which)).unwrap_or_default();
        if self.is_on(&of_pins) {
            return self.state_on();
        }
        let is_shared = pins.is_some_and(|(_, which)| which == BusPins::Header);
        match (&self.refused, of_pins) {
            (_, PinFacts { holder: Some(by), .. }) if !is_shared => BusState::Held { by },
            (Some(Refused::Held(by)), _) => BusState::Held { by: by.clone() },
            (_, PinFacts { is_level_off: true, .. }) | (Some(Refused::NoLevel), _) => BusState::NoLevel,
            (_, PinFacts { holder, .. }) => BusState::Off { takes_from: holder },
        }
    }

    /// Whether the bus is on. What the pins say comes first: something else may have turned it on or off. Without them
    /// it is on after a configure of this tile, or when a line reads high.
    fn is_on(&self, pins: &PinFacts) -> bool {
        if self.refused == Some(Refused::Off) {
            return false;
        }
        let was_turned_on = matches!(self.config, Some(I2cConfig { mode: I2cMode::Master { .. }, .. }));
        let is_a_line_high = self.lines.as_ref().is_some_and(|lines| lines.is_scl_high || lines.is_sda_high);
        pins.is_ours.unwrap_or(was_turned_on || is_a_line_high)
    }

    fn state_on(&self) -> BusState {
        match &self.lines {
            Some(lines) if !lines.is_scl_high || !lines.is_sda_high => {
                BusState::Stuck { scl_low: !lines.is_scl_high, sda_low: !lines.is_sda_high }
            }
            _ => BusState::On { config: self.config },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::{HeaderFunction, SbuFunction};
    use ww_si::Volt;

    fn facts(scl: bool, sda: bool) -> Facts {
        let lines = I2cLinesState { is_scl_high: scl, is_sda_high: sda, scl: None, sda: None };
        Facts { reached: Some(Ok(())), lines: Some(lines), ..Facts::default() }
    }

    fn pins(sbu: SbuFunction, level: u16) -> Pins {
        Pins {
            sbu: Some(sbu),
            header: Some(HeaderFunction::Uart),
            vio: Some(Volt::milli(level)),
            ..Pins::default()
        }
    }

    fn on_sbu(facts: &Facts, pins: &Pins) -> BusState {
        facts.state(Some((pins, BusPins::Sbu)))
    }

    #[test]
    fn a_bus_is_away_until_its_device_answers() {
        assert_eq!(Facts::default().state(None), BusState::Reading);
        let gone = Facts {
            reached: Some(Err("No device is connected".to_owned())),
            ..facts(true, true)
        };
        assert_eq!(gone.state(None).why_not().as_deref(), Some("No device is connected"));
    }

    #[test]
    fn the_pins_say_whether_a_bus_is_on() {
        let low = facts(false, false);
        assert_eq!(on_sbu(&low, &pins(SbuFunction::Off, 3_300)), BusState::Off { takes_from: None });
        assert_eq!(on_sbu(&low, &pins(SbuFunction::I2c, 3_300)), BusState::Stuck { scl_low: true, sda_low: true });
        assert!(on_sbu(&facts(true, true), &pins(SbuFunction::I2c, 3_300)).is_on(), "something else turned it on");
        assert_eq!(on_sbu(&low, &pins(SbuFunction::Off, 0)), BusState::NoLevel);
        let held = on_sbu(&low, &pins(SbuFunction::Swd, 0));
        assert_eq!(
            held,
            BusState::Held { by: "In use by an SWD session".to_owned() },
            "the holder comes before the level"
        );
    }

    #[test]
    fn the_header_is_taken_without_a_refusal() {
        let state = facts(false, false).state(Some((&pins(SbuFunction::Off, 3_300), BusPins::Header)));
        assert!(matches!(&state, BusState::Off { takes_from: Some(by) } if by.starts_with("In use by")), "{state:?}");
    }

    #[test]
    fn a_device_without_pins_tells_by_its_lines_and_refusals() {
        assert!(facts(true, true).state(None).is_on());
        assert_eq!(facts(true, false).state(None), BusState::Stuck { scl_low: false, sda_low: true });
        assert_eq!(facts(false, false).state(None), BusState::Off { takes_from: None });
        let refused = |refused| Facts { refused: Some(refused), ..facts(false, false) }.state(None);
        assert_eq!(refused(Refused::NoLevel), BusState::NoLevel);
        assert_eq!(
            refused(Refused::Held("In use by uart[0]".to_owned())).why_not().as_deref(),
            Some("In use by uart[0]")
        );
    }
}
