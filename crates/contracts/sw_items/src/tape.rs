//! One tape of a project: its run, name and span, as a user item of the project, so a saved project lists its tapes
//! as the session that wrote them did.
//!
//! The item is about the whole project, without anchors; one item per tape, put again when the tape is renamed or its
//! recording stops, and deleted when the tape is removed. The payload is a [Tape] in shrink_wrap bytes.

use eventfull_core::RunId;
use ww_api::prelude::*;
use ww_si::Nanos;

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE): `sw_items::Tape`.
pub const TAPE_PATH: &str = "Tape";

/// Longest name of a tape, in bytes.
pub const NAME_MAX: usize = 64;

/// One tape, as the project stores it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Tape<'i> {
    /// The run that holds the tape's tracks.
    pub run: RunId,
    /// How it began.
    pub kind: TapeKind,
    /// Its name.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// When it began, from the zero of the session that wrote it.
    pub start: Nanos<i64>,
    /// When its recording stopped, from the same zero; none while it was written.
    pub end: Option<Nanos<i64>>,
}

/// How a tape began.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum TapeKind {
    /// A recording started it.
    Recording,
    /// An act on hardware while nothing recorded.
    Bench,
    /// A file opened into the session, such as a sound file.
    #[since = "w1.2"]
    File,
}
