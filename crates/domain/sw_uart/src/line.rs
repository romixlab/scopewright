//! The line settings of a port: the choices the terminal offers, each checked against what the port can do.

use ww_si::prefix::One;
use ww_si::units::Bit;
use ww_si::ww_numeric::NumericValue;
use ww_si::{Count, Fixed, Overflow, Prefix, Rounding, Volt};
use ww_uart::{Baud, CapabilitiesOwned, DataBits, IDLE_CHARS_DEFAULT, Mode, Parity, StopBits, UartConfig};

/// The baud rates the terminal lists, slowest first; any other within the port's range may be typed.
pub const BAUD_RATES: [Baud; 15] = [
    rate(300),
    rate(1_200),
    rate(2_400),
    rate(4_800),
    rate(9_600),
    rate(19_200),
    rate(38_400),
    rate(57_600),
    rate(115_200),
    rate(230_400),
    rate(460_800),
    rate(921_600),
    rate(1_000_000),
    rate(2_000_000),
    rate(3_000_000),
];

/// A whole number of baud.
const fn rate(baud: u32) -> Baud {
    Baud::from_parts(Prefix::Unit, NumericValue::U32(baud))
}

/// The settings a terminal starts with: 115 200 Bd, 8 data bits, no parity, 1 stop bit, no flow control.
#[must_use]
pub fn default_config() -> UartConfig {
    UartConfig {
        baud_rate: rate(115_200),
        data_bits: DataBits::Eight,
        parity: Parity::None,
        stop_bits: StopBits::Stop1,
        mode: Mode::Asynchronous,
        prevent_back_feed: false,
        io_level: None,
        idle_chars: Count::new(IDLE_CHARS_DEFAULT),
    }
}

/// The settings in the usual short form: "115200 8N1".
#[must_use]
pub fn short(config: &UartConfig) -> String {
    let whole = config.baud_rate.to_in::<u32>(Prefix::Unit, Rounding::NearestEven, Overflow::Checked);
    let rate = whole.map_or_else(|| config.baud_rate.to_string(), |rate| rate.to_string());
    let parity = match config.parity {
        Parity::None => 'N',
        Parity::Odd => 'O',
        Parity::Even => 'E',
        Parity::Unknown(_) => '?',
    };
    let width = data(config.data_bits).map_or_else(|| "?".to_owned(), |data| data.get().to_string());
    format!("{rate} {width}{parity}{}", stop(config.stop_bits).get())
}

/// Data bits per character as a number, `None` for a setting this version doesn't know.
#[must_use]
pub fn data(data: DataBits) -> Option<Fixed<Bit, One, u8>> {
    let bits = match data {
        DataBits::Five => 5,
        DataBits::Six => 6,
        DataBits::Seven => 7,
        DataBits::Eight => 8,
        DataBits::Nine => 9,
        DataBits::Unknown(_) => return None,
    };
    Some(Fixed::new(bits))
}

/// Stop bits as a number.
#[must_use]
pub fn stop(stop: StopBits) -> Fixed<Bit, One, u8> {
    match stop {
        StopBits::Stop1 => Fixed::new(1),
        StopBits::Stop2 => Fixed::new(2),
    }
}

/// The name of a mode, as the terminal lists it.
#[must_use]
pub fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Asynchronous => "no flow control",
        Mode::HardwareFlowControl => "RTS/CTS",
        Mode::SoftwareFlowControl => "XON/XOFF",
        Mode::HighZ => "high-Z",
        Mode::Test => "pin test",
        Mode::Unknown(_) => "unknown mode",
    }
}

/// Why the port cannot run in `mode`, `None` when it can.
#[must_use]
pub fn mode_unavailable(mode: Mode, capabilities: &CapabilitiesOwned) -> Option<&'static str> {
    let (has, reason) = match mode {
        Mode::Asynchronous => (true, ""),
        Mode::HardwareFlowControl => (capabilities.hw_flow_control, "the port has no RTS/CTS flow control"),
        Mode::SoftwareFlowControl => (capabilities.sw_flow_control, "the port has no XON/XOFF flow control"),
        Mode::HighZ => (capabilities.high_z_mode, "the port cannot release its pins to high-Z"),
        Mode::Test => (capabilities.test_mode, "the port has no manual pin control"),
        Mode::Unknown(_) => (false, "a mode this version of Scopewright doesn't know"),
    };
    (!has).then_some(reason)
}

/// Why the port cannot run at `baud`, `None` when it can.
#[must_use]
pub fn baud_unavailable(rate: &Baud, capabilities: &CapabilitiesOwned) -> Option<String> {
    let (min, max) = (&capabilities.min_baud_rate, &capabilities.max_baud_rate);
    if rate < min {
        Some(format!("below the port's lowest rate, {min}"))
    } else if rate > max {
        Some(format!("above the port's highest rate, {max}"))
    } else {
        None
    }
}

/// Why the port cannot hold TX low against back-feeding, `None` when it can.
#[must_use]
pub fn back_feed_unavailable(capabilities: &CapabilitiesOwned) -> Option<&'static str> {
    (!capabilities.back_feed_detector).then_some("the port has no back-feed detector")
}

/// The IO levels the port offers; empty when it has no level translators.
#[must_use]
pub fn io_levels(capabilities: &CapabilitiesOwned) -> Vec<Volt> {
    capabilities.io_levels.iter().copied().collect()
}

/// Every reason the port cannot take `config`; empty when it can.
#[must_use]
pub fn unsupported(config: &UartConfig, capabilities: &CapabilitiesOwned) -> Vec<String> {
    let mut reasons = Vec::new();
    reasons.extend(baud_unavailable(&config.baud_rate, capabilities));
    reasons.extend(mode_unavailable(config.mode, capabilities).map(str::to_owned));
    if config.prevent_back_feed {
        reasons.extend(back_feed_unavailable(capabilities).map(str::to_owned));
    }
    if let Some(level) = config.io_level
        && !capabilities.io_levels.iter().any(|offered| *offered == level)
    {
        reasons.push(format!("the port offers no IO level of {level}"));
    }
    reasons
}

#[cfg(test)]
mod tests {
    use super::{baud_unavailable, default_config, mode_unavailable, short, unsupported};
    use ww_api::prelude::MaxLen;
    use ww_si::Volt;
    use ww_uart::{Baud, Bytes, CapabilitiesOwned, Mode, Parity, StopBits, UartConfig};

    fn port() -> CapabilitiesOwned {
        CapabilitiesOwned {
            min_baud_rate: Baud::base(1_200u32),
            max_baud_rate: Baud::mega(3u32),
            io_levels: MaxLen::new(vec![Volt::milli(1_800u16), Volt::milli(3_300u16)]).expect("two levels fit"),
            io_level_min: None,
            io_level_max: None,
            hw_flow_control: true,
            sw_flow_control: false,
            high_z_mode: true,
            test_mode: false,
            back_feed_detector: false,
            rx_buffer: Bytes::new(512),
            tx_buffer: Bytes::new(256),
        }
    }

    #[test]
    fn short_form() {
        assert_eq!(short(&default_config()), "115200 8N1");
        let odd = UartConfig {
            parity: Parity::Odd,
            stop_bits: StopBits::Stop2,
            ..default_config()
        };
        assert_eq!(short(&odd), "115200 8O2");
    }

    #[test]
    fn reasons() {
        let port = port();
        assert_eq!(mode_unavailable(Mode::HardwareFlowControl, &port), None);
        assert_eq!(mode_unavailable(Mode::SoftwareFlowControl, &port), Some("the port has no XON/XOFF flow control"));
        assert_eq!(
            baud_unavailable(&Baud::base(300u32), &port).as_deref(),
            Some("below the port's lowest rate, 1200 Bd")
        );
        assert_eq!(
            baud_unavailable(&Baud::base(3_000_001u32), &port).as_deref(),
            Some("above the port's highest rate, 3 MBd")
        );
        assert!(unsupported(&default_config(), &port).is_empty(), "115200 8N1 runs everywhere");
        let asked = UartConfig {
            mode: Mode::Test,
            prevent_back_feed: true,
            io_level: Some(Volt::milli(5_000u16)),
            ..default_config()
        };
        assert_eq!(unsupported(&asked, &port).len(), 3, "{:?}", unsupported(&asked, &port));
    }
}
