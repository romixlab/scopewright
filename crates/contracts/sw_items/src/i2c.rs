//! One I2C transaction the app sent: a span item of a bus's I2C track, from the call's start to its answer (I2C-2).
//!
//! The payload is an [I2cCall] in shrink_wrap bytes, with its span too, as an [Act](crate::act::Act) holds its own.
//! It keeps the bytes each part moved, so the track reads like a bus monitor's for the transactions the app made.

#[cfg(feature = "std")]
pub use crate::i2c_text::{address_text, bytes_text};
use ww_api::prelude::*;
use ww_i2c::I2cAddress;
use ww_si::{Bytes, Nanos};

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE): `sw_items::I2cCall`.
pub const I2C_CALL_PATH: &str = "I2cCall";
/// The label of every I2C track; each bus's track adds [DEVICE_DIMENSION] and [BUS_DIMENSION].
pub const I2C_LABEL: &str = "I2C";
/// The dimension that tells the device: its role ("pw0").
pub const DEVICE_DIMENSION: &str = "device";
/// The dimension that tells the bus on the device: its path ("i2c\[0\]").
pub const BUS_DIMENSION: &str = "bus";

/// Most parts of one transaction, as many as `ww_i2c` takes in one call.
pub const PARTS_MAX: usize = 16;
/// Most bytes one part moves, as many as `ww_i2c` writes or reads in one call.
pub const PART_BYTES_MAX: usize = 512;
/// Longest error text of a transaction the bus did not do, in bytes.
pub const ERROR_TEXT_MAX: usize = 128;

/// One I2C transaction, as a bus's I2C track stores it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct I2cCall<'i> {
    /// When the call started, from the session's zero.
    pub start: Nanos<i64>,
    /// When it was answered, from the session's zero; never before `start`.
    pub end: Nanos<i64>,
    /// The chip addressed.
    pub addr: I2cAddress,
    /// The parts in bus order, a repeated start between two.
    pub parts: MaxLen<RefVec<'i, I2cPart<'i>>, PARTS_MAX>,
    /// How it ended.
    pub outcome: I2cOutcome<'i>,
}

/// One part of a transaction: what went one way between two starts.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum I2cPart<'i> {
    /// Bytes written to the chip.
    Write {
        /// The bytes, as sent.
        data: MaxLen<RefVec<'i, u8>, PART_BYTES_MAX>,
    },
    /// Bytes read from the chip.
    Read {
        /// How many were asked for.
        len: Bytes<u16>,
        /// What came back; none when the transaction failed.
        data: MaxLen<RefVec<'i, u8>, PART_BYTES_MAX>,
    },
}

/// How a transaction ended.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum I2cOutcome<'i> {
    /// Every byte was acknowledged.
    Done,
    /// The chip did not acknowledge.
    Nack {
        /// The part it happened in, from 0.
        part: u8,
        /// The byte on the bus within that part, as `ww_i2c` counts it: 0 the address, n the n-th data byte; none
        /// when the device can't tell.
        byte: Option<u16>,
    },
    /// The bus or the device failed it, with this error.
    Failed {
        /// The error's text.
        error: MaxLen<&'i str, ERROR_TEXT_MAX>,
    },
}

const _: () = assert!(PARTS_MAX == 16, "as many parts as ww_i2c's i2c_transaction takes");
const _: () = assert!(PART_BYTES_MAX == ww_i2c::MAX_WRITE_LEN.get() as usize, "a write part holds one call's write");
const _: () = assert!(PART_BYTES_MAX == ww_i2c::MAX_READ_LEN.get() as usize, "a read part holds one call's read");
