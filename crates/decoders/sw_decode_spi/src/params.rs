//! The parameters of the decoder.

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;
use sw_decode_api::Params;
use sw_items::spi::SPI_WORD_BITS_MAX;
use sw_lines::{Filter, PaceOf, Setup};
use ww_api::prelude::*;
use ww_si::units::Bit;
use ww_si::{Count, Nanos};

ww_api::source_bundle!();

/// The line of chip select.
pub(crate) const CS: u8 = 0;
/// The line of the clock.
pub(crate) const SCK: u8 = 1;
/// The line of the data to the chip.
pub(crate) const MOSI: u8 = 2;
/// The line of the data from the chip.
pub(crate) const MISO: u8 = 3;

/// Longest parameters in bytes.
const PARAMS_MAX: usize = 64;

/// How a bus is read.
#[derive_shrink_wrap(borrowed, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct SpiParams {
    /// Clock polarity and phase.
    pub mode: SpiMode,
    /// The lowest bit of a word comes first.
    pub lsb_first: bool,
    /// Chip select is asserted when high.
    pub cs_active_high: bool,
    /// Bits of a word, from 1 to 32.
    pub word: Count<Bit, u8>,
    /// Which pulses are too short to count.
    pub filter: LineFilter,
    /// Without a chip select, how long the clock rests before a transfer ended; `None` for eight usual half periods.
    pub pause: Option<Nanos<u64>>,
}

/// The four modes of SPI.
#[derive_shrink_wrap(borrowed, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum SpiMode {
    /// The clock rests low, data is read at its rising edge.
    Mode0,
    /// The clock rests low, data is read at its falling edge.
    Mode1,
    /// The clock rests high, data is read at its falling edge.
    Mode2,
    /// The clock rests high, data is read at its rising edge.
    Mode3,
}

impl SpiMode {
    /// Whether data is read as the clock rises.
    pub(crate) const fn reads_rising(self) -> bool {
        matches!(self, Self::Mode0 | Self::Mode3)
    }
}

/// Which pulses of the lines are too short to count.
#[derive_shrink_wrap(borrowed, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum LineFilter {
    /// Those shorter than an eighth of the usual half period of the clock.
    Auto,
    /// None: every pulse counts.
    Off,
    /// Those shorter than this.
    Shorter(Nanos<u64>),
}

impl Default for SpiParams {
    fn default() -> Self {
        Self {
            mode: SpiMode::Mode0,
            lsb_first: false,
            cs_active_high: false,
            word: Count::new(8),
            filter: LineFilter::Auto,
            pause: None,
        }
    }
}

/// Why parameters are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamsError {
    /// The bytes are no parameters of an SPI decoder.
    NotParams,
    /// No word has so many bits.
    Word(Count<Bit, u8>),
}

impl fmt::Display for ParamsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotParams => f.write_str("the bytes are no parameters of the SPI decoder"),
            Self::Word(bits) => write!(f, "a word has 1 to {} bits, not {}", SPI_WORD_BITS_MAX.get(), bits.get()),
        }
    }
}

impl core::error::Error for ParamsError {}

impl SpiParams {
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

    /// How the lines are read for these parameters.
    pub(crate) fn setup(&self) -> Setup {
        let filter = match self.filter {
            // one of a later version is refused by [read]
            LineFilter::Auto | LineFilter::Unknown(_) => Filter::Auto,
            LineFilter::Off => Filter::Off,
            LineFilter::Shorter(time) => Filter::Set(time),
        };
        Setup {
            filters: vec![filter; crate::SPI_LINES.len()],
            pace: PaceOf::Clock { line: SCK, select: Some(CS) },
        }
    }
}

/// What the decoder says of its parameters.
pub(crate) fn params() -> Params {
    let mut hash = [0; 8];
    for (to, from) in hash.iter_mut().zip(SOURCE_API_HASH.iter()) {
        *to = *from;
    }
    Params {
        hash,
        model: ww_api::type_bundle!(crate::params::SpiParams).to_vec(),
        initial: SpiParams::default().encode(),
    }
}

/// The parameters `bytes` hold; those of a new decoder for no bytes.
pub(crate) fn read(bytes: &[u8]) -> Result<SpiParams, ParamsError> {
    if bytes.is_empty() {
        return Ok(SpiParams::default());
    }
    let params = SpiParams::from_ww_bytes(bytes).or(Err(ParamsError::NotParams))?;
    if matches!(params.mode, SpiMode::Unknown(_)) || matches!(params.filter, LineFilter::Unknown(_)) {
        return Err(ParamsError::NotParams);
    }
    if params.word.get() == 0 || params.word > SPI_WORD_BITS_MAX {
        return Err(ParamsError::Word(params.word));
    }
    Ok(params)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters_come_back_and_wrong_ones_are_refused() {
        let params = SpiParams {
            mode: SpiMode::Mode3,
            filter: LineFilter::Shorter(Nanos::new(20)),
            pause: Some(Nanos::new(u64::MAX)),
            ..SpiParams::default()
        };
        assert_eq!(read(&params.encode()), Ok(params));
        assert_eq!(read(&[]), Ok(SpiParams::default()));
        let long = SpiParams { word: Count::new(33), ..params };
        assert_eq!(read(&long.encode()), Err(ParamsError::Word(Count::new(33))));
        assert_eq!(read(&[0xFF]), Err(ParamsError::NotParams));
    }
}
