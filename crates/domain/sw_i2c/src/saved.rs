//! A saved transaction as a file holds it, for the lists on this PC and for the bus's file in a project.
//!
//! One with `write` and no `read` is a write, with `read` and no `write` a read, with both a write-read.

use crate::text::{TextError, address_text, bytes_text, parse_address, parse_bytes};
use core::fmt;
use serde::{Deserialize, Serialize};
use sw_library_api::{I2C_WRITE_MAX, I2C_WRITE_READ_MAX, I2cTransactionKindOwned, I2cTransactionOwned, NAME_MAX};
use ww_api::prelude::*;
use ww_si::Bytes;

/// A transaction as a file holds it.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Saved {
    #[serde(default)]
    name: String,
    addr: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    write: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    read: Option<u16>,
}

/// Why what a file holds is no transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedError {
    /// Its address or its bytes are none.
    Text(TextError),
    /// It neither writes nor reads.
    Nothing,
    /// Its name is longer than [NAME_MAX].
    Name,
}

impl fmt::Display for SavedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(why) => why.fmt(f),
            Self::Nothing => f.write_str("a transaction writes or reads"),
            Self::Name => write!(f, "a name is at most {NAME_MAX} bytes"),
        }
    }
}

impl core::error::Error for SavedError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Text(why) => Some(why),
            Self::Nothing | Self::Name => None,
        }
    }
}

impl From<TextError> for SavedError {
    fn from(why: TextError) -> Self {
        Self::Text(why)
    }
}

impl Saved {
    /// `transaction` as a file holds it.
    pub(crate) fn of(transaction: &I2cTransactionOwned) -> Self {
        let (write, read) = match &transaction.kind {
            I2cTransactionKindOwned::Write { data } => (Some(bytes_text(data)), None),
            I2cTransactionKindOwned::Read { len } => (None, Some(len.get())),
            I2cTransactionKindOwned::WriteRead { write, len } => (Some(bytes_text(write)), Some(len.get())),
            I2cTransactionKindOwned::Unknown(_) => (None, None),
        };
        Self {
            name: transaction.name.to_string(),
            addr: address_text(transaction.addr),
            write,
            read,
        }
    }

    /// The transaction.
    pub(crate) fn transaction(&self) -> Result<I2cTransactionOwned, SavedError> {
        let addr = parse_address(&self.addr)?;
        let kind = match (&self.write, self.read) {
            (Some(write), None) => I2cTransactionKindOwned::Write { data: bytes::<I2C_WRITE_MAX>(write)? },
            (None, Some(len)) => I2cTransactionKindOwned::Read { len: Bytes::new(len) },
            (Some(write), Some(len)) => {
                I2cTransactionKindOwned::WriteRead { write: bytes::<I2C_WRITE_READ_MAX>(write)?, len: Bytes::new(len) }
            }
            (None, None) => return Err(SavedError::Nothing),
        };
        // the only way it fails is its length
        let name = MaxLen::new(self.name.clone()).map_err(|_too_long| SavedError::Name)?;
        Ok(I2cTransactionOwned { name, addr, kind })
    }
}

/// The bytes `text` names, at most `MAX`.
fn bytes<const MAX: usize>(text: &str) -> Result<MaxLen<Vec<u8>, MAX>, SavedError> {
    MaxLen::new(parse_bytes(text, MAX)?).map_err(|_too_long| TextError::TooManyBytes { max: MAX }.into())
}
