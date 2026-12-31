//! The parameters of the decoder.

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;
use sw_decode_api::Params;
use sw_lines::{Filter, PaceOf, Setup};
use ww_api::prelude::*;
use ww_si::units::{Baud, Bit};
use ww_si::{Count, Fixed, Nanos, prefix::One};

/// Longest parameters in bytes.
const PARAMS_MAX: usize = 64;
/// The bits a character may have.
const BITS: core::ops::RangeInclusive<u8> = 5..=9;
/// The bits an item has room for in each character.
const ROOM: u8 = 8;
/// The nanoseconds of a second.
const SECOND: u64 = 1_000_000_000;

/// How a UART line is read.
#[derive_shrink_wrap(borrowed, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct UartParams {
    /// The bits a second.
    pub baud: Fixed<Baud, One, u32>,
    /// Data bits of a character, from 5 to 8. Characters of 9 bits are refused: an item holds bytes.
    pub bits: Count<Bit, u8>,
    /// The parity bit after them.
    pub parity: Parity,
    /// How long the line rests after a character at least.
    pub stop: StopBits,
    /// The line rests low, as behind an RS-232 driver.
    pub inverted: bool,
    /// The shortest pulse that counts; `None` for an eighth of a bit.
    pub filter: Option<Nanos<u64>>,
}

/// The parity bit of a character.
#[derive_shrink_wrap(borrowed, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Parity {
    /// There is none.
    None,
    /// The ones of the character and the bit are even in number.
    Even,
    /// They are odd in number.
    Odd,
}

/// The stop bits of a character.
#[derive_shrink_wrap(borrowed, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum StopBits {
    /// One bit.
    One,
    /// Two bits.
    Two,
}

impl Default for UartParams {
    fn default() -> Self {
        Self {
            baud: Fixed::new(115_200),
            bits: Count::new(8),
            parity: Parity::None,
            stop: StopBits::One,
            inverted: false,
            filter: None,
        }
    }
}

/// Why parameters are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamsError {
    /// The bytes are no parameters of a UART decoder.
    NotParams,
    /// No line runs at 0 bits a second.
    Baud,
    /// No character has so many bits.
    Bits(Count<Bit, u8>),
    /// Characters have so many bits, and an item has no room for them.
    NoRoom(Count<Bit, u8>),
}

impl fmt::Display for ParamsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotParams => f.write_str("the bytes are no parameters of the UART decoder"),
            Self::Baud => f.write_str("a line runs at 1 bit a second at least"),
            Self::Bits(bits) => write!(f, "a character has {} to {} bits, not {}", BITS.start(), BITS.end(), bits.get()),
            Self::NoRoom(bits) => write!(f, "characters of {} bits are not decoded: a received byte holds {ROOM}", bits.get()),
        }
    }
}

impl core::error::Error for ParamsError {}

impl UartParams {
    /// The parameters in shrink_wrap bytes, as the decoder takes them.
    ///
    /// # Panics
    ///
    /// Never: the buffer holds the longest parameters.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut buffer = vec![0; PARAMS_MAX];
        self.to_ww_bytes(&mut buffer).expect("the buffer holds the longest parameters").to_vec()
    }

    /// The parameters `bytes` hold; those of a new decoder for no bytes.
    ///
    /// # Errors
    ///
    /// [ParamsError] for others.
    pub fn read(bytes: &[u8]) -> Result<Self, ParamsError> {
        if bytes.is_empty() {
            return Ok(Self::default());
        }
        let params = Self::from_ww_bytes(bytes).or(Err(ParamsError::NotParams))?;
        if matches!(params.parity, Parity::Unknown(_)) || matches!(params.stop, StopBits::Unknown(_)) {
            return Err(ParamsError::NotParams);
        }
        if params.baud.get() == 0 {
            return Err(ParamsError::Baud);
        }
        if !BITS.contains(&params.bits.get()) {
            return Err(ParamsError::Bits(params.bits));
        }
        if params.bits.get() > ROOM {
            return Err(ParamsError::NoRoom(params.bits));
        }
        Ok(params)
    }

    /// How the line is read for these parameters.
    pub(crate) fn setup(&self) -> Setup {
        let bit = SECOND / u64::from(self.baud.get().max(1));
        Setup {
            filters: vec![self.filter.map_or(Filter::Auto, Filter::Set); crate::UART_LINES.len()],
            pace: PaceOf::Bit(Nanos::new(bit)),
        }
    }
}

/// What the decoder says of its parameters.
pub(crate) fn params() -> Params {
    Params {
        hash: crate::items::SOURCE_API_HASH,
        model: ww_api::type_bundle!(crate::params::UartParams).to_vec(),
        initial: UartParams::default().encode(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters_come_back_and_wrong_ones_are_refused() {
        let params = UartParams {
            parity: Parity::Odd,
            filter: Some(Nanos::new(20)),
            ..UartParams::default()
        };
        assert_eq!(UartParams::read(&params.encode()), Ok(params));
        assert_eq!(UartParams::read(&[]), Ok(UartParams::default()));
        let long = UartParams { bits: Count::new(10), ..params };
        assert_eq!(UartParams::read(&long.encode()), Err(ParamsError::Bits(Count::new(10))));
        let wide = UartParams { bits: Count::new(9), ..params };
        assert_eq!(UartParams::read(&wide.encode()), Err(ParamsError::NoRoom(Count::new(9))));
        let still = UartParams { baud: Fixed::new(0), ..params };
        assert_eq!(UartParams::read(&still.encode()), Err(ParamsError::Baud));
    }
}
