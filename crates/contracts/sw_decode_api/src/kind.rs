//! What a decoder is: its name, its inputs and outputs, its parameters.

use crate::Decoder;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// The type of the items of a track: the crate that defines it and its path there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemType {
    /// The id of the crate: `sw_items`.
    pub krate: &'static str,
    /// The type's path in the crate: `I2cCall`.
    pub path: &'static str,
}

/// An input or an output of a decoder: one track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Port {
    /// Its name: `transactions`.
    pub name: &'static str,
    /// The type of its items.
    pub item: ItemType,
}

/// What the library lists of a decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct About {
    /// Its id, kept in projects: `usb-pd`.
    pub id: &'static str,
    /// Its name: `USB Power Delivery`.
    pub name: &'static str,
    /// What it decodes, as a sentence.
    pub description: &'static str,
    /// The tracks it reads.
    pub inputs: &'static [Port],
    /// The tracks it writes.
    pub outputs: &'static [Port],
}

/// The parameters a decoder takes: a type of the decoder's own crate.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Params {
    /// The hash of the type, given back with the parameters.
    pub hash: [u8; 8],
    /// The wire_weaver model of the type, to edit the parameters and to turn JSON into their bytes.
    pub model: Vec<u8>,
    /// The parameters a new decoder starts with, in shrink_wrap bytes.
    pub initial: Vec<u8>,
}

/// The parameters of a decoder that takes none.
pub fn no_params() -> Params {
    Params::default()
}

/// The parameters given to a decoder are no value of its type, or one it cannot work with, with the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadParams(pub String);

impl fmt::Display for BadParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the decoder does not take these parameters: {}", self.0)
    }
}

impl core::error::Error for BadParams {}

/// A decoder as its crate exports it, one `pub static DECODER` each.
pub struct DecoderKind {
    /// What it is.
    pub about: About,
    /// The parameters it takes.
    pub params: fn() -> Params,
    /// A new decoder with the parameters `params`, in shrink_wrap bytes; those of [Params::initial] always work.
    pub make: fn(params: &[u8]) -> Result<Box<dyn Decoder>, BadParams>,
}

impl fmt::Debug for DecoderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecoderKind").field("about", &self.about).finish_non_exhaustive()
    }
}
