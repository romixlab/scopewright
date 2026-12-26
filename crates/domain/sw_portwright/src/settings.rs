//! What the dongle keeps over a power cycle: what it does at power-on, its button, the plug's UART, the meter and the
//! limits of plug VBUS (DEV-3).

use crate::send::{self, NotSendable};
use core::fmt;
use core::ops::RangeInclusive;
use portwright_api::{ButtonAction, MeterDeadband, VbusMode};
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_si::ww_numeric::NumericValue;
use ww_si::{Ampere, Millis, Overflow, Prefix, Rounding, Second, Volt, Watt};
use ww_uart::{Baud, DataBits, Parity, StopBits};

pub use ww_uart::UartConfig;

/// The setting [PowerOn::plug_vbus].
pub const PLUG_VBUS: &str = "device.settings.plug_vbus_at_boot";
/// The setting [PowerOn::vio].
pub const VIO: &str = "device.settings.vio_at_boot";
/// The setting [Settings::button_action].
pub const BUTTON: &str = "device.settings.button_action";
/// The setting [Settings::uart_plug].
pub const UART: &str = "device.settings.uart_plug";
/// The setting [MeterStart::window].
pub const METER_WINDOW: &str = "device.settings.meter_window";
/// The setting [MeterStart::deadband].
pub const METER_DEADBAND: &str = "device.settings.meter_deadband";
/// The setting [VbusLimits::cut_current].
pub const CUT_CURRENT: &str = "device.settings.plug_vbus_cut_current";
/// The setting [VbusLimits::reverse_margin].
pub const REVERSE_MARGIN: &str = "device.settings.plug_vbus_reverse_margin";

/// From VIO off to its highest level.
pub const VIO_LEVELS: RangeInclusive<Volt> = millivolts(0)..=millivolts(3_300);
/// The lowest level of VIO that is not off.
pub const VIO_LOWEST: Volt = millivolts(1_200);
/// The currents the hardware can cut plug VBUS at.
pub const CUT_CURRENTS: RangeInclusive<Ampere> = milliamperes(3_600)..=milliamperes(6_000);
/// How far plug VBUS may be allowed above the computer's.
pub const REVERSE_MARGINS: RangeInclusive<Volt> = millivolts(800)..=millivolts(5_000);

/// The voltage limit of plug VBUS where none is kept yet: enough for 5 V of USB.
const VBUS_VOLTAGE: Volt = millivolts(5_500);
/// The current limit of plug VBUS where none is kept yet.
const VBUS_CURRENT: Ampere = milliamperes(2_000);

/// Whole millivolts: the firmware reads no fractions.
const fn millivolts(whole: u32) -> Volt {
    Volt::from_parts(Prefix::Milli, NumericValue::U32(whole))
}

/// Whole milliamperes, as [millivolts].
const fn milliamperes(whole: u32) -> Ampere {
    Ampere::from_parts(Prefix::Milli, NumericValue::U32(whole))
}

/// What the settings last said.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// What the dongle does when it gets power.
    pub power_on: PowerOn,
    /// What a press of the button does.
    pub button_action: Option<ButtonAction>,
    /// How the plug's UART starts.
    pub uart_plug: Option<UartConfig>,
    /// How the meter starts.
    pub meter: MeterStart,
    /// The limits of plug VBUS in any mode.
    pub limits: VbusLimits,
}

impl Model for Settings {
    // the settings cannot be followed, and another program may change them
    const READ_EVERY: Option<Millis<u32>> = Some(Millis::new(2_000));

    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new()
            .read(PLUG_VBUS)
            .read(VIO)
            .read(BUTTON)
            .read(UART)
            .read(METER_WINDOW)
            .read(METER_DEADBAND)
            .read(CUT_CURRENT)
            .read(REVERSE_MARGIN))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            BUTTON => self.button_action = Some(value.read()?),
            UART => self.uart_plug = Some(value.read()?),
            _ => {
                self.power_on.take(value)?;
                self.meter.take(value)?;
                self.limits.take(value)?;
            }
        }
        Ok(())
    }
}

/// What the dongle does when it gets power.
#[derive(Debug, Clone, Default)]
pub struct PowerOn {
    /// Plug VBUS from the next start on.
    pub plug_vbus: Option<VbusMode>,
    /// VIO from the next start on; 0 V is off.
    pub vio: Option<Volt>,
}

impl PowerOn {
    /// Takes `value` when it is one of these settings.
    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            PLUG_VBUS => self.plug_vbus = Some(value.read()?),
            VIO => self.vio = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }

    /// Plug VBUS on at power-on, with the voltage limit that is kept, or 5.5 V.
    pub fn vbus_on(&self) -> Result<VbusMode, NotSendable> {
        Ok(VbusMode::ForceOn { max_voltage: self.vbus_voltage()? })
    }

    /// Plug VBUS on at power-on with every limit: the voltage of [Self::vbus_on], 2 A, and the power of the two.
    pub fn vbus_auto(&self) -> Result<VbusMode, NotSendable> {
        let max_voltage = self.vbus_voltage()?;
        let max_power = send::watts(Watt::base(max_voltage.to_f64() * VBUS_CURRENT.to_f64()))?;
        let trip_delay = match &self.plug_vbus {
            Some(VbusMode::Auto { trip_delay, .. }) => *trip_delay,
            _ => Millis::new(0),
        };
        Ok(VbusMode::Auto { max_voltage, max_current: VBUS_CURRENT, max_power, trip_delay })
    }

    /// The voltage limit that is kept.
    fn vbus_voltage(&self) -> Result<Volt, NotSendable> {
        match &self.plug_vbus {
            Some(VbusMode::ForceOn { max_voltage } | VbusMode::Auto { max_voltage, .. }) => send::volts(*max_voltage),
            _ => Ok(VBUS_VOLTAGE),
        }
    }

    /// The level of VIO that `wanted` asks for. Below [VIO_LOWEST] there is only off: from off it goes to the lowest
    /// level, from a level to off.
    pub fn vio_for(&self, wanted: Volt) -> Volt {
        let off = *VIO_LEVELS.start();
        let is_on = self.vio.is_some_and(|level| level > off);
        if wanted >= VIO_LOWEST {
            wanted
        } else if is_on || wanted <= off {
            off
        } else {
            VIO_LOWEST
        }
    }
}

/// How the meter starts.
#[derive(Debug, Clone, Default)]
pub struct MeterStart {
    /// The averaging window.
    pub window: Option<Second>,
    /// The smallest moves it reports.
    pub deadband: Option<MeterDeadband>,
}

impl MeterStart {
    /// Takes `value` when it is one of these settings.
    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            METER_WINDOW => self.window = Some(value.read()?),
            METER_DEADBAND => self.deadband = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }
}

/// The limits of plug VBUS that hold in any mode.
#[derive(Debug, Clone, Default)]
pub struct VbusLimits {
    /// The current at which the hardware cuts plug VBUS.
    pub cut_current: Option<Ampere>,
    /// How far plug VBUS may be above the computer's before it goes off.
    pub reverse_margin: Option<Volt>,
}

impl VbusLimits {
    /// Takes `value` when it is one of these settings.
    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            CUT_CURRENT => self.cut_current = Some(value.read()?),
            REVERSE_MARGIN => self.reverse_margin = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }
}

/// The letters of the data bits in a format such as 8N1.
const DATA_BITS: [(char, DataBits); 5] = [
    ('5', DataBits::Five),
    ('6', DataBits::Six),
    ('7', DataBits::Seven),
    ('8', DataBits::Eight),
    ('9', DataBits::Nine),
];
/// The letters of the parity.
const PARITIES: [(char, Parity); 3] = [('N', Parity::None), ('E', Parity::Even), ('O', Parity::Odd)];
/// The letters of the stop bits.
const STOP_BITS: [(char, StopBits); 2] = [('1', StopBits::Stop1), ('2', StopBits::Stop2)];

/// The letter of `value` in `letters`; `?` for a value of a newer firmware.
fn letter<T: PartialEq>(letters: &[(char, T)], value: &T) -> char {
    letters.iter().find(|(_, known)| known == value).map_or('?', |(letter, _)| *letter)
}

/// The value `letters` gives the letter `typed`.
fn value_of<T: Copy>(letters: &[(char, T)], typed: char) -> Option<T> {
    letters.iter().find(|(letter, _)| *letter == typed.to_ascii_uppercase()).map(|(_, value)| *value)
}

/// Speed and format of `config` as a person writes them: `115 200 8N1`, the thousands apart by a thin space.
pub fn uart_text(config: &UartConfig) -> String {
    let whole = config.baud_rate.to_in::<u32>(Prefix::Unit, Rounding::NearestEven, Overflow::Checked);
    let digits = whole.map_or_else(|| config.baud_rate.to_string(), |rate| rate.to_string());
    let mut text = String::new();
    for (place, digit) in digits.chars().enumerate() {
        if whole.is_some() && place > 0 && (digits.len() - place).is_multiple_of(3) {
            text.push('\u{2009}');
        }
        text.push(digit);
    }
    text.push(' ');
    text.push(letter(&DATA_BITS, &config.data_bits));
    text.push(letter(&PARITIES, &config.parity));
    text.push(letter(&STOP_BITS, &config.stop_bits));
    text
}

/// A text that is no speed and format of a UART.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UartTextError;

impl fmt::Display for UartTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Write the speed and the format as 115200 8N1")
    }
}

impl std::error::Error for UartTextError {}

/// `known` with the speed and the format of `text`, the inverse of [uart_text]. The one that is left out stays.
///
/// # Errors
///
/// [UartTextError] for any other text.
pub fn uart_from(known: &UartConfig, text: &str) -> Result<UartConfig, UartTextError> {
    let mut config = known.clone();
    let mut parts: Vec<&str> = text.split_whitespace().collect();
    if let Some((data_bits, parity, stop_bits)) = parts.last().copied().and_then(format_of) {
        parts.pop();
        (config.data_bits, config.parity, config.stop_bits) = (data_bits, parity, stop_bits);
        if parts.is_empty() {
            return Ok(config);
        }
    }
    let rate = parts.concat().parse::<u32>().ok().filter(|rate| *rate > 0);
    config.baud_rate = Baud::base(rate.ok_or(UartTextError)?);
    Ok(config)
}

/// The format `text` names: `8N1`.
fn format_of(text: &str) -> Option<(DataBits, Parity, StopBits)> {
    let mut letters = text.chars();
    let data_bits = value_of(&DATA_BITS, letters.next()?)?;
    let parity = value_of(&PARITIES, letters.next()?)?;
    let stop_bits = value_of(&STOP_BITS, letters.next()?)?;
    letters.next().is_none().then_some((data_bits, parity, stop_bits))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Count;
    use ww_uart::{IDLE_CHARS_DEFAULT, Mode};

    fn uart() -> UartConfig {
        UartConfig {
            baud_rate: Baud::base(115_200_u32),
            data_bits: DataBits::Eight,
            parity: Parity::None,
            stop_bits: StopBits::Stop1,
            mode: Mode::Asynchronous,
            prevent_back_feed: true,
            io_level: None,
            idle_chars: Count::new(IDLE_CHARS_DEFAULT),
        }
    }

    fn with_vbus(mode: VbusMode) -> PowerOn {
        PowerOn { plug_vbus: Some(mode), ..PowerOn::default() }
    }

    #[test]
    fn a_setting_is_taken_by_its_name() {
        let mut settings = Settings::default();
        let margin = Value::of(REVERSE_MARGIN, None, &Volt::milli(900_u32)).expect("a voltage");
        settings.take(&margin).expect("a voltage");
        let window = Value::of(METER_WINDOW, None, &Second::milli(10_u32)).expect("a time");
        settings.take(&window).expect("a time");
        let button = Value::of(BUTTON, None, &ButtonAction::CycleVbus).expect("an action");
        settings.take(&button).expect("an action");
        assert_eq!(settings.meter.window, Some(Second::milli(10_u32)));
        assert_eq!(settings.limits.reverse_margin, Some(Volt::milli(900_u32)));
        assert_eq!(settings.button_action, Some(ButtonAction::CycleVbus));
        assert_eq!(settings.power_on.vio, None);
    }

    #[test]
    fn vbus_keeps_the_voltage_limit_the_dongle_has() {
        let nine = Volt::milli(9_000_u32);
        let kept = with_vbus(VbusMode::ForceOn { max_voltage: nine }).vbus_auto().expect("it fits");
        let all = VbusMode::Auto {
            max_voltage: nine,
            max_current: Ampere::milli(2_000_u32),
            max_power: Watt::milli(18_000_u32),
            trip_delay: Millis::new(0),
        };
        assert_eq!(kept, all);
        assert_eq!(with_vbus(all).vbus_on().expect("it fits"), VbusMode::ForceOn { max_voltage: nine });
        let first = with_vbus(VbusMode::ForceOff).vbus_on().expect("it fits");
        assert_eq!(first, VbusMode::ForceOn { max_voltage: Volt::milli(5_500_u32) });
    }

    #[test]
    fn vio_has_no_level_between_off_and_its_lowest() {
        let at = |level: u32| PowerOn { vio: Some(Volt::milli(level)), ..PowerOn::default() };
        let asked = |level: u32| Volt::milli(level);
        assert_eq!(at(0).vio_for(asked(70)), VIO_LOWEST);
        assert_eq!(at(0).vio_for(asked(0)), asked(0));
        assert_eq!(at(1_200).vio_for(asked(1_130)), asked(0));
        assert_eq!(at(1_200).vio_for(asked(1_800)), asked(1_800));
    }

    #[test]
    fn a_uart_reads_back_as_it_is_written() {
        assert_eq!(uart_text(&uart()), "115\u{2009}200 8N1");
        assert_eq!(uart_from(&uart(), &uart_text(&uart())), Ok(uart()));
        let slow = uart_from(&uart(), "9600 7e2").expect("a speed and a format");
        assert_eq!(uart_text(&slow), "9\u{2009}600 7E2");
        assert!(slow.prevent_back_feed);
    }

    #[test]
    fn what_a_uart_text_leaves_out_stays() {
        let faster = uart_from(&uart(), "1 000 000").expect("a speed");
        assert_eq!(uart_text(&faster), "1\u{2009}000\u{2009}000 8N1");
        let even = uart_from(&uart(), "8E1").expect("a format");
        assert_eq!(uart_text(&even), "115\u{2009}200 8E1");
    }

    #[test]
    fn a_text_that_is_no_uart_is_refused() {
        for text in ["", "fast", "0 8N1", "9600 8X1", "9600 8N12", "99999999999"] {
            assert_eq!(uart_from(&uart(), text), Err(UartTextError), "{text}");
        }
    }
}
