//! Every call of an I2C bus as one request with its answer: turn it on or off, scan it, look at its lines, free it,
//! switch its pull-ups, send a transaction.
//!
//! What sends a request finds its method with [named_path](crate::named_path) under [BusRequest::method], calls it with
//! [BusRequest::args], and hands the answer's bytes to [BusRequest::answer].

use crate::call::{self, Reply, WireError};
use sw_library_api::I2cTransactionOwned;
use ww_api::prelude::*;
use ww_i2c::{Cycle, I2cAddress, I2cCapabilitiesOwned, I2cConfig, I2cError, I2cLinesState, I2cMode, MAX_SCAN, Second};
use ww_si::{Count, Hertz, Hz, Millis};

/// Slowest clock a bus is asked for.
pub const SPEED_MIN: Hz<u32> = Hz::new(10_000);
/// Fastest clock a bus is asked for.
pub const SPEED_MAX: Hz<u32> = Hz::new(400_000);
/// The clock a bus is turned on with unless another one was chosen.
pub const SPEED_PRESET: Hz<u32> = Hz::new(100_000);
/// Longest a chip may hold the clock low.
pub const STRETCH_MAX: Millis<u32> = Millis::new(1_000);
/// Clock pulses that free a chip stuck in the middle of a byte: its eight bits and the acknowledge bit.
pub const FREE_PULSES: Count<Cycle, u8> = Count::new(9);

/// A call of one I2C bus.
#[derive(Debug, Clone, PartialEq)]
pub enum BusRequest {
    /// What the bus can do.
    Capabilities,
    /// Turn it on with these settings, or off: see [on] and [off].
    Configure(I2cConfig),
    /// Read a byte at each address a chip can have.
    Scan,
    /// Whether the lines are high.
    Lines,
    /// Clock pulses and a stop, for a chip that holds the data line low.
    Free(Count<Cycle, u8>),
    /// Switch the device's own pull-ups.
    SetPullups(bool),
    /// Whether the device's own pull-ups are on.
    Pullups,
    /// Send this transaction.
    Send(I2cTransactionOwned),
}

/// What a bus answered to a [BusRequest].
#[derive(Debug, Clone)]
pub enum BusAnswer {
    /// To [BusRequest::Capabilities].
    Capabilities(Box<I2cCapabilitiesOwned>),
    /// To [BusRequest::Configure]: the settings in force, whose speed may be another than the one asked for.
    Configured(I2cConfig),
    /// To [BusRequest::Scan]: the addresses that answered, by rising address.
    Found(Vec<I2cAddress>),
    /// To [BusRequest::Lines] and [BusRequest::Free].
    Lines(I2cLinesState),
    /// To [BusRequest::SetPullups]: they are switched.
    Switched,
    /// To [BusRequest::Pullups].
    Pullups(bool),
    /// To [BusRequest::Send], a refusal of the chip or the bus included.
    Reply(Reply),
    /// The bus refused any other request.
    Refused(I2cError),
}

/// The settings of a bus that is on at `speed`; `None` for `stretch_timeout` leaves the device's own.
pub fn on(speed: Hz<u32>, stretch_timeout: Option<Millis<u32>>) -> I2cConfig {
    let mode = I2cMode::Master {
        speed: Hertz::base(speed.get()),
        monitor: false,
        stretch_timeout: stretch_timeout.map(|time| Second::milli(time.get())),
    };
    I2cConfig { mode, io_level: None }
}

/// The settings of a bus that is off: its pins are free for others.
pub const fn off() -> I2cConfig {
    I2cConfig { mode: I2cMode::Disabled, io_level: None }
}

/// The speed a bus with the settings `config` runs at; `None` while it is off or has none in whole hertz.
pub fn speed(config: &I2cConfig) -> Option<Hz<u32>> {
    match &config.mode {
        I2cMode::Master { speed, .. } => speed.to_fixed(),
        I2cMode::Disabled | I2cMode::MonitorOnly | I2cMode::Unknown(_) => None,
    }
}

/// The argument of `i2c_configure`.
#[derive_shrink_wrap(owned)]
#[derive(Debug, Clone, PartialEq)]
struct ConfigureArgsOwned {
    config: I2cConfig,
}

/// The argument of `i2c_wiggle_clock`.
#[derive_shrink_wrap(owned)]
#[derive(Debug, Clone, PartialEq)]
struct FreeArgsOwned {
    count: Count<Cycle, u8>,
}

/// The argument of `i2c_set_pullups`.
#[derive_shrink_wrap(owned)]
#[derive(Debug, Clone, PartialEq)]
struct PullupsArgsOwned {
    enabled: bool,
}

impl BusRequest {
    /// The method of `ww_i2c::I2c` that does it.
    pub const fn method(&self) -> &'static str {
        match self {
            Self::Capabilities => "i2c_capabilities",
            Self::Configure(_) => "i2c_configure",
            Self::Scan => "i2c_scan",
            Self::Lines => "i2c_lines_state",
            Self::Free(_) => "i2c_wiggle_clock",
            Self::SetPullups(_) => "i2c_set_pullups",
            Self::Pullups => "i2c_pullups",
            Self::Send(transaction) => call::method_of(transaction).name(),
        }
    }

    /// The bytes of the method's arguments.
    ///
    /// # Errors
    ///
    /// [WireError] for a transaction of a kind this version does not know.
    pub fn args(&self) -> Result<Vec<u8>, WireError> {
        Ok(match self {
            Self::Capabilities | Self::Scan | Self::Lines | Self::Pullups => Vec::new(),
            Self::Configure(config) => ConfigureArgsOwned { config: *config }.to_ww_bytes_owned()?,
            Self::Free(count) => FreeArgsOwned { count: *count }.to_ww_bytes_owned()?,
            Self::SetPullups(enabled) => PullupsArgsOwned { enabled: *enabled }.to_ww_bytes_owned()?,
            Self::Send(transaction) => call::call(transaction)?.1,
        })
    }

    /// What the answer `bytes` of the method says.
    ///
    /// # Errors
    ///
    /// [WireError] for bytes that are no answer of it.
    pub fn answer(&self, bytes: &[u8]) -> Result<BusAnswer, WireError> {
        match self {
            Self::Capabilities => read::<I2cCapabilitiesOwned>(bytes, |capabilities| BusAnswer::Capabilities(Box::new(capabilities))),
            Self::Lines => read(bytes, BusAnswer::Lines),
            Self::Pullups => read(bytes, BusAnswer::Pullups),
            Self::Configure(_) => told(bytes, BusAnswer::Configured),
            Self::Free(_) => told(bytes, BusAnswer::Lines),
            Self::SetPullups(_) => told(bytes, |()| BusAnswer::Switched),
            Self::Scan => told(bytes, |found: MaxLen<Vec<I2cAddress>, MAX_SCAN>| BusAnswer::Found(found.into_inner())),
            Self::Send(transaction) => call::reply(call::method_of(transaction), bytes).map(BusAnswer::Reply),
        }
    }
}

/// The answer `bytes` of a method that always answers, made with `answer`.
fn read<T: DeserializeShrinkWrapOwned>(bytes: &[u8], answer: impl FnOnce(T) -> BusAnswer) -> Result<BusAnswer, WireError> {
    Ok(answer(T::from_ww_bytes_owned(bytes)?))
}

/// The answer `bytes` of a method that may refuse, made with `answer`.
fn told<T>(bytes: &[u8], answer: impl FnOnce(T) -> BusAnswer) -> Result<BusAnswer, WireError>
where
    Result<T, I2cError>: DeserializeShrinkWrapOwned,
{
    Ok(Result::<T, I2cError>::from_ww_bytes_owned(bytes)?.map_or_else(BusAnswer::Refused, answer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bus_that_is_off_has_no_speed() {
        assert_eq!(speed(&on(SPEED_PRESET, None)), Some(SPEED_PRESET));
        assert_eq!(speed(&off()), None);
    }

    #[test]
    fn a_refusal_is_an_answer() {
        let refused: Result<I2cConfig, I2cError> = Err(I2cError::BusStuck { scl_low: false, sda_low: true });
        let bytes = refused.to_ww_bytes_owned().expect("bytes");
        let answer = BusRequest::Configure(off()).answer(&bytes).expect("an answer");
        assert!(
            matches!(answer, BusAnswer::Refused(I2cError::BusStuck { scl_low: false, sda_low: true })),
            "{answer:?}"
        );
    }
}
