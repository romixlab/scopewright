//! The parameters of the decoder.

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;
use ww_api::prelude::*;
use ww_si::Nanos;

/// Longest parameters in bytes.
const PARAMS_MAX: usize = 64;
/// The filter of a new decoder: what a chip of the I2C specification has to suppress (tSP).
const SPIKE: Nanos<u64> = Nanos::new(50);

/// How an I2C bus is read.
#[derive_shrink_wrap(borrowed, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct I2cParams {
    /// The shortest pulse that counts, on either line; 0 for every pulse. A start or stop counts only while SCL was high for
    /// this long.
    pub filter: Nanos<u64>,
}

impl Default for I2cParams {
    fn default() -> Self {
        Self { filter: SPIKE }
    }
}

/// Why parameters are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamsError {
    /// The bytes are no parameters of an I2C decoder.
    NotParams,
}

impl fmt::Display for ParamsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the bytes are no parameters of the I2C decoder")
    }
}

impl core::error::Error for ParamsError {}

impl I2cParams {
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
        Self::from_ww_bytes(bytes).or(Err(ParamsError::NotParams))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters_come_back() {
        let params = I2cParams { filter: Nanos::new(20) };
        assert_eq!(I2cParams::read(&params.encode()), Ok(params));
        assert_eq!(I2cParams::read(&[]), Ok(I2cParams::default()));
    }
}
