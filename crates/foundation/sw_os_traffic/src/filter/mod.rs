//! A capture filter as people write it, `tcp port 443 and not host 10.0.0.1`, as the program the kernel runs.
//!
//! The programs ask the kernel for the kind of a packet and for the start of what it carries. So one program fits every link
//! type, and a VLAN tag that the card took off does not matter.

mod code;
mod text;

use crate::{FilterStep, STEPS_MAX};
use core::fmt;
use ww_si::Bytes;

/// Longest text of a filter, in bytes.
pub const FILTER_TEXT_MAX: usize = 1_024;

/// Why a text is no filter, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterError {
    /// Where in the text it goes wrong.
    pub at: Bytes<u32>,
    /// What is wrong, as a sentence without its full stop.
    pub why: String,
}

impl fmt::Display for FilterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, at character {}", self.why, self.at.get().saturating_add(1))
    }
}

impl core::error::Error for FilterError {}

/// The program for the filter `text`; `None` for an empty one, which lets everything through.
///
/// # Errors
///
/// The text is no filter, or its program is longer than the kernel takes.
pub fn filter(text: &str) -> Result<Option<Vec<FilterStep>>, FilterError> {
    let failed = |why: &str| FilterError { at: Bytes::new(0), why: why.to_owned() };
    if text.len() > FILTER_TEXT_MAX {
        return Err(failed("the filter is too long"));
    }
    let Some(tree) = text::read(text)? else { return Ok(None) };
    let steps = code::steps(&tree);
    if steps.len() > STEPS_MAX {
        return Err(failed("the filter needs more steps than the kernel takes"));
    }
    Ok(Some(steps))
}

/// What a packet must be.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tree {
    /// All of these.
    All(Vec<Tree>),
    /// One of these at least.
    Any(Vec<Tree>),
    /// Not this.
    Not(Box<Tree>),
    /// A number in it compares so.
    Is(Test),
}

/// A number of a packet, compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Test {
    of: Of,
    /// The bits of it that count.
    mask: u32,
    compare: Compare,
    to: u32,
}

/// How a number is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compare {
    Equal,
    AtLeast,
}

/// Which number of a packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Of {
    /// The kind of what the frame carries, as Ethernet numbers it.
    Kind,
    /// Of what the frame carries, `size` at `at`.
    Net { at: u32, size: Size },
    /// 2 bytes, `at` behind an IPv4 header of any length.
    Behind { at: u32 },
}

/// How large a number is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Size {
    Byte,
    Half,
    Word,
}

impl Test {
    /// Whether `of` is `to`.
    const fn equal(of: Of, to: u32) -> Self {
        Self { of, mask: u32::MAX, compare: Compare::Equal, to }
    }
}
