//! Register maps as TOML files: `files/regmaps/<name>.toml` in a project, or the same file kept on this PC (I2C-5).
//!
//! [parse] reads a file and [text] writes one. A map written and read again is the same. A mistake is refused with its
//! line, a key nobody knows too, so a slip of the pen is not lost.
//!
//! ```toml
//! format = "scopewright-regmap"
//! version = 1
//! id = "example-monitor"
//! chip = "Example Monitor"
//! description = "Measures a voltage and tells when it is too high."
//! address = "0x40"
//!
//! [check]
//! from = "FE"
//! expect = "54 49"
//!
//! [[group]]
//! name = "Measured"
//! addresses = ["0x02-0x03", "0x07"]
//!
//! [[register]]
//! address = "0x00"
//! name = "Configuration"
//! bytes = 2
//! access = "read-write"
//!
//! [[register.field]]
//! bits = "15"
//! name = "RST"
//! description = "Resets the chip."
//!
//! [[register.field]]
//! bits = "2:0"
//! name = "MODE"
//! values = ["power-down", "once", "again and again"]
//!
//! [[register]]
//! address = "0x02"
//! name = "Voltage"
//! bytes = 2
//! signed = true
//! times = 125
//! divide = 100
//! decimals = 3
//! unit = "V"
//! ```
//!
//! - Addresses are hex with `0x`, bits are `high:low` or one bit, the bytes of the check are pairs of hex digits.
//! - The registers stand by rising address, the fields of each by falling bit.
//! - Of the map, `description`, `address`, `check` and `group` may be left out. `register_address_bytes` is 1 or 2, 1
//!   when left out. `step` says what the next address is: `"byte"`, the preset, or `"register"`.
//! - `order` is `"high-first"`, the preset, or `"low-first"`. Beside `chip` it holds for every register without one.
//! - `access` is `"read"`, the preset, `"read-write"` or `"clear-bits"`.
//! - A register with fields is bits. Any other is a number: times `times`, divided by `divide`, plus `plus`, with
//!   `decimals` digits after the point. Left out, they change nothing.
//! - The check writes `ask` first, where it stands there, then reads as many bytes as `expect` has from `from`. Only the
//!   bits that are 1 in `mask` count; without it all do.

mod error;
mod form;
mod notation;
mod place;
mod read;
mod write;

pub use error::{FileError, Why};

use crate::ChipMap;
use alloc::collections::BTreeSet;
use alloc::string::String;
use form::{Form, Head};

/// Most bytes of a map file: 1 MiB.
pub const FILE_MAX: usize = 1 << 20;

/// What the file names its format.
const FORMAT: &str = "scopewright-regmap";
/// The version of the format that is read and written.
const FORMAT_VERSION: u32 = 1;

/// The map the file `text` holds.
///
/// # Errors
///
/// [FileError] with the line for a text that is no map file, or whose map is outside the limits of
/// [ChipMap::check_limits].
pub fn parse(text: &str) -> Result<ChipMap, FileError> {
    if text.len() > FILE_MAX {
        return Err(FileError::whole(Why::TooLong));
    }
    // a file of a newer version is refused for that, whatever else is new in it
    let head: Head = toml::from_str(text).map_err(|why| FileError::toml(text, why))?;
    head.check().map_err(|refused| refused.of(text))?;
    let form: Form = toml::from_str(text).map_err(|why| FileError::toml(text, why))?;
    form.map().map_err(|refused| refused.of(text))
}

/// The file that holds `map`.
///
/// # Errors
///
/// [FileError] when the map is outside its limits or too long for a file, so nothing is written that could not be read
/// again.
pub fn text(map: &ChipMap) -> Result<String, FileError> {
    map.check_limits().map_err(|error| FileError::whole(Why::Map(error)))?;
    if group_named_twice(map).is_some() {
        return Err(FileError::whole(Why::GroupTwice));
    }
    let text = toml::to_string(&Form::of(map)).map_err(|why| FileError::whole(Why::Write(why)))?;
    if text.len() > FILE_MAX {
        return Err(FileError::whole(Why::TooLong));
    }
    Ok(text)
}

/// The place of the first group whose name an earlier one has: a list could not tell the two apart.
fn group_named_twice(map: &ChipMap) -> Option<usize> {
    let mut names = BTreeSet::new();
    map.groups.iter().position(|group| !names.insert(&*group.name))
}
