//! What is wrong with a frame.

use super::FrameNumber;
use core::fmt;
use ww_api::prelude::*;
use ww_si::Bytes;

/// The path of a trouble's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const TROUBLE_PATH: &str = "net::Trouble";
/// Longest name of a layer, in bytes.
pub const LAYER_NAME_MAX: usize = 32;

/// What is wrong with a part of a frame.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum TroubleKind {
    /// The capture kept fewer bytes than the frame had, and the layer needs one that is gone.
    Cut,
    /// The frame itself ends within the layer.
    Short,
    /// A length in the header cannot be: shorter than the header, or longer than what holds it.
    Length,
    /// A checksum does not match the bytes.
    Checksum,
    /// A field holds a value its standard does not allow.
    Value,
    /// More layers lie in one another than are read.
    Deep,
    /// The packet belongs to a connection past the most that are followed.
    Untracked,
}

/// Something wrong with a frame: an instant item at the frame's time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Trouble<'i> {
    /// The frame.
    pub frame: FrameNumber,
    /// The layer it is in, by its name in filters: `tcp`.
    pub layer: MaxLen<&'i str, LAYER_NAME_MAX>,
    /// What is wrong.
    pub kind: TroubleKind,
    /// Where in the frame, from its first byte.
    pub at: Bytes<u32>,
}

impl fmt::Display for TroubleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Cut => "the capture kept too few bytes of the frame",
            Self::Short => "the frame ends too early",
            Self::Length => "a length that cannot be",
            Self::Checksum => "the checksum does not match",
            Self::Value => "a value the standard does not allow",
            Self::Deep => "too many layers in one another",
            Self::Untracked => "too many connections to follow this one",
            Self::Unknown(_) => "a trouble this version has no name for",
        })
    }
}
