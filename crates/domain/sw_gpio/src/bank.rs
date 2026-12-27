//! A GPIO bank as a panel shows it (GPIO-1). A device can have several: the panel's one is at [Device::path].

use std::collections::BTreeMap;
use std::sync::Arc;
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_gpio::{BankCapabilitiesOwned, IoLevel, Level, Mode, PinCapabilitiesOwned, Pull, Speed, units};
use ww_si::{Index, Millis};

/// Which pin of its bank, by the number the device gave it.
pub type PinIndex = Index<units::Pin, u32>;

/// Most pins of a bank that are read: the first ones. Each costs a few requests a round.
pub const PINS_MAX: usize = 32;
/// The time between two readings of the levels: a device does not tell of a change by itself.
const LEVELS_EVERY: Millis<u32> = Millis::new(500);
/// What is read of each pin. The mode comes before the level: it says whether the level means anything.
const PIN_METHODS: [&str; 4] = ["capabilities", "mode", "output_level", "input_level"];
/// The properties of each pin.
const PIN_PROPERTIES: [&str; 2] = ["pull", "speed"];

/// What the bank last said.
#[derive(Debug, Clone, Default)]
pub struct Bank {
    /// Its name: `header`.
    pub name: Option<String>,
    /// What the whole bank can do.
    pub capabilities: Option<BankCapabilitiesOwned>,
    /// Its pins, by the device's own numbers.
    pub pins: BTreeMap<PinIndex, Pin>,
}

/// One reading of a pin's level. Two are equal only when they are the same reading, not when they found the same level: so
/// whoever keeps the last one it took knows a new one, also after the device came back and its pins started anew.
#[derive(Debug, Clone)]
pub struct Reading(Arc<Level>);

impl Reading {
    /// The level it found.
    pub fn level(&self) -> Level {
        *self.0
    }
}

impl PartialEq for Reading {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Reading {}

/// What one pin last said.
#[derive(Debug, Clone, Default)]
pub struct Pin {
    /// What it can do, and its name.
    pub capabilities: Option<PinCapabilitiesOwned>,
    /// How it is set up.
    pub mode: Option<Mode>,
    /// The resistor that holds it while nothing drives it.
    pub pull: Option<Pull>,
    /// How fast its output changes.
    pub speed: Option<Speed>,
    /// The level its output drives, or would drive.
    pub output: Option<Level>,
    /// The newest reading of its level, also one taken while it was off.
    input: Option<Reading>,
    /// Whether a reading ever found a level, which one of a pin that is off does not.
    had_level: bool,
}

impl Model for Bank {
    const READ_EVERY: Option<Millis<u32>> = Some(LEVELS_EVERY);

    async fn plan(device: &Device) -> Result<Plan, Error> {
        let bank = device.path();
        let mut plan = Plan::new().call(format!("{bank}.name")).call(format!("{bank}.capabilities"));
        for pin in device.indices(&format!("{bank}.pin")).await?.into_iter().take(PINS_MAX) {
            for method in PIN_METHODS {
                plan = plan.call(format!("{bank}.pin[{pin}].{method}"));
            }
            for property in PIN_PROPERTIES {
                plan = plan.read(format!("{bank}.pin[{pin}].{property}"));
            }
        }
        Ok(plan)
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        if let Some((pin, item)) = value.element("pin") {
            return self.pins.entry(Index::new(pin)).or_default().take(item, value);
        }
        match value.element("gpio") {
            Some((_, "name")) => self.name = Some(value.read()?),
            Some((_, "capabilities")) => self.capabilities = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }
}

impl Bank {
    /// The signal levels the bank can work at, lowest first as the device lists them.
    pub fn io_levels(&self) -> &[IoLevel] {
        self.capabilities.as_ref().map_or(&[], |capabilities| capabilities.io_levels.as_slice())
    }

    /// What holds `pin`, when that is another function of the device: a mode the pin cannot be asked for. The device
    /// may name it; a bank says no more than that.
    pub fn holder(&self, pin: &Pin) -> Option<&str> {
        let Some(Mode::Custom(id)) = pin.mode else { return None };
        if pin.can_mode(Mode::Custom(id)) == Some(true) {
            return None;
        }
        let names = self.capabilities.as_ref().map(|capabilities| &capabilities.custom_mode);
        let name = names.and_then(|names| names.get(usize::from(id.get())));
        Some(name.map_or("another function", String::as_str))
    }
}

impl Pin {
    /// Takes `value` as the pin's `item`: one of its levels, or how it is set up.
    fn take(&mut self, item: &str, value: &Value) -> Result<(), Error> {
        match item {
            "output_level" => self.output = Some(value.read()?),
            "input_level" => self.read_level(value.read()?),
            _ => self.take_setup(item, value)?,
        }
        Ok(())
    }

    /// Takes `value` as the `item` of the pin's setup: what it can do, and what a click on its row changes.
    fn take_setup(&mut self, item: &str, value: &Value) -> Result<(), Error> {
        match item {
            "capabilities" => self.capabilities = Some(value.read()?),
            "mode" => self.mode = Some(value.read()?),
            "pull" => self.pull = Some(value.read()?),
            "speed" => self.speed = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }

    /// Takes `level` as the newest reading. A pin that is off reads nothing.
    fn read_level(&mut self, level: Level) {
        self.input = Some(Reading(Arc::new(level)));
        self.had_level |= !self.is_off();
    }

    /// The name printed beside it: `H0`.
    pub fn name(&self) -> Option<&str> {
        self.capabilities
            .as_ref()
            .map(|capabilities| capabilities.name.as_str())
            .filter(|name| !name.is_empty())
    }

    /// Whether it is off: high impedance, with no digital level.
    pub fn is_off(&self) -> bool {
        matches!(self.mode, Some(Mode::Analog | Mode::HighZ))
    }

    /// Whether it drives a level.
    pub fn is_driving(&self) -> bool {
        self.mode.is_some_and(|mode| mode.is_driving())
    }

    /// Whether a pull does anything: on an input and on an output that only drives low.
    pub fn uses_pull(&self) -> bool {
        matches!(self.mode, Some(Mode::Input | Mode::OpenDrainOutput))
    }

    /// The level it reads now; `None` while it is off or not read yet.
    pub fn level(&self) -> Option<Level> {
        self.input.as_ref().filter(|_| !self.is_off()).map(Reading::level)
    }

    /// The newest reading, also one taken while the pin was off, which says nothing of its level: [Self::level] is `None`
    /// then.
    pub fn reading(&self) -> Option<&Reading> {
        self.input.as_ref()
    }

    /// Whether it had a level at any time since the device is known.
    pub fn had_level(&self) -> bool {
        self.had_level
    }

    /// Whether it can be set to `mode`; `None` while the pin has not said.
    pub fn can_mode(&self, mode: Mode) -> Option<bool> {
        self.capabilities.as_ref().map(|capabilities| capabilities.modes.contains(&mode))
    }

    /// Whether it can be set to `pull`; `None` while the pin has not said.
    pub fn can_pull(&self, pull: Pull) -> Option<bool> {
        self.capabilities.as_ref().map(|capabilities| capabilities.pulls.contains(&pull))
    }

    /// Whether it can be set to `speed`; `None` while the pin has not said.
    pub fn can_speed(&self, speed: Speed) -> Option<bool> {
        self.capabilities.as_ref().map(|capabilities| capabilities.speeds.contains(&speed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned;

    fn take<T: SerializeShrinkWrapOwned>(bank: &mut Bank, name: &str, value: &T) {
        let value = Value::of(name, None, value).expect("the value fits a message");
        bank.take(&value).expect("a value of the item's type");
    }

    fn pin(bank: &Bank, at: u32) -> &Pin {
        bank.pins.get(&Index::new(at)).expect("the pin was read")
    }

    fn capabilities(modes: Vec<Mode>) -> PinCapabilitiesOwned {
        PinCapabilitiesOwned {
            modes: MaxLen::new(modes).expect("few modes"),
            pulls: MaxLen::new(vec![Pull::None, Pull::Up]).expect("few pulls"),
            speeds: MaxLen::new(vec![Speed::Slow]).expect("few speeds"),
            events: false,
            name: MaxLen::new("H3".to_owned()).expect("a short name"),
        }
    }

    #[test]
    fn each_value_goes_to_its_pin() {
        let mut bank = Bank::default();
        take(&mut bank, "gpio[1].name", &"header".to_owned());
        take(&mut bank, "gpio[1].pin[3].mode", &Mode::Input);
        take(&mut bank, "gpio[1].pin[3].pull", &Pull::Up);
        take(&mut bank, "gpio[1].pin[3].speed", &Speed::Fast);
        take(&mut bank, "gpio[1].pin[3].input_level", &Level::High);
        take(&mut bank, "gpio[1].pin[0].output_level", &Level::Low);
        assert_eq!(bank.name.as_deref(), Some("header"));
        let third = pin(&bank, 3);
        assert_eq!((third.mode, third.pull, third.speed), (Some(Mode::Input), Some(Pull::Up), Some(Speed::Fast)));
        assert_eq!((third.level(), third.output), (Some(Level::High), None));
        assert_eq!(pin(&bank, 0).output, Some(Level::Low));
    }

    #[test]
    fn a_pin_says_its_name_and_what_it_can_do() {
        let mut bank = Bank::default();
        take(&mut bank, "gpio[1].pin[3].mode", &Mode::Input);
        assert_eq!((pin(&bank, 3).name(), pin(&bank, 3).can_mode(Mode::Input)), (None, None));
        take(&mut bank, "gpio[1].pin[3].capabilities", &capabilities(vec![Mode::Input]));
        let third = pin(&bank, 3);
        assert_eq!(third.name(), Some("H3"));
        assert_eq!((third.can_mode(Mode::Input), third.can_mode(Mode::PushPullOutput)), (Some(true), Some(false)));
        assert_eq!((third.can_pull(Pull::Up), third.can_pull(Pull::Down)), (Some(true), Some(false)));
        assert_eq!((third.can_speed(Speed::Slow), third.can_speed(Speed::Fast)), (Some(true), Some(false)));
    }

    #[test]
    fn a_pin_that_is_off_has_no_level() {
        let mut bank = Bank::default();
        take(&mut bank, "gpio[1].pin[0].mode", &Mode::Input);
        take(&mut bank, "gpio[1].pin[0].input_level", &Level::High);
        assert_eq!((pin(&bank, 0).level(), pin(&bank, 0).had_level()), (Some(Level::High), true));
        take(&mut bank, "gpio[1].pin[0].mode", &Mode::Analog);
        take(&mut bank, "gpio[1].pin[0].input_level", &Level::Low);
        assert_eq!(pin(&bank, 0).level(), None);
        assert!(pin(&bank, 0).had_level(), "before it was off");
    }

    #[test]
    fn a_pin_that_was_always_off_never_had_a_level() {
        let mut bank = Bank::default();
        take(&mut bank, "gpio[1].pin[0].mode", &Mode::Analog);
        take(&mut bank, "gpio[1].pin[0].input_level", &Level::Low);
        assert!(!pin(&bank, 0).had_level());
    }

    #[test]
    fn two_readings_of_one_level_are_two() {
        let mut bank = Bank::default();
        take(&mut bank, "gpio[1].pin[0].input_level", &Level::High);
        let first = pin(&bank, 0).reading().cloned();
        assert_eq!(first.as_ref(), pin(&bank, 0).reading(), "nothing was read since");
        take(&mut bank, "gpio[1].pin[0].input_level", &Level::High);
        assert_ne!(first.as_ref(), pin(&bank, 0).reading());
        assert_eq!(first.map(|first| first.level()), pin(&bank, 0).level());
    }

    #[test]
    fn a_pull_is_for_an_input_and_an_open_drain() {
        let of = |mode| Pin { mode: Some(mode), ..Pin::default() };
        let used = [Mode::Input, Mode::OpenDrainOutput, Mode::PushPullOutput, Mode::Analog].map(|mode| of(mode).uses_pull());
        assert_eq!(used, [true, true, false, false]);
    }

    #[test]
    fn a_mode_nobody_can_ask_for_is_another_functions() {
        let held = Mode::Custom(Index::new(1));
        let mut bank = Bank::default();
        take(&mut bank, "gpio[1].pin[1].mode", &held);
        assert_eq!(bank.holder(pin(&bank, 1)), Some("another function"));
        let whole = BankCapabilitiesOwned {
            io_levels: MaxLen::new(vec![IoLevel::new(3_300)]).expect("one level"),
            io_level_min: None,
            io_level_max: None,
            push_pull: true,
            open_drain: true,
            input: true,
            individually_configurable_pins: true,
            custom_mode: vec!["SPI".to_owned(), "UART".to_owned()],
            custom_pull: Vec::new(),
            custom_speed: Vec::new(),
        };
        take(&mut bank, "gpio[1].capabilities", &whole);
        assert_eq!(bank.holder(pin(&bank, 1)), Some("UART"));
        assert_eq!(bank.io_levels().len(), 1);
        take(&mut bank, "gpio[1].pin[1].capabilities", &capabilities(vec![held]));
        assert_eq!(bank.holder(pin(&bank, 1)), None, "a mode the pin offers holds nothing");
    }
}
