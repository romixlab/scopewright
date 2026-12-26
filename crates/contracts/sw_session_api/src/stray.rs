//! A recording the project holds that is on no tape (REC-24).

use sw_api_types::{RunId, SessionTime, TAPE_NAME_MAX};
use ww_api::prelude::*;
use ww_si::Nanos;

/// Most recordings on no tape listed at once: the earliest; the others follow once these are on a tape.
pub const STRAYS_MAX: usize = 64;

/// A recording the project holds that no tape lists, as a crash or a full disk leaves one (REC-24).
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StrayRun<'i> {
    /// Its run, as `session.tapes.adopt` takes it.
    pub run: RunId,
    /// What it was recorded from, the name its tape gets: the sound card, or the roles of the devices.
    pub name: MaxLen<&'i str, TAPE_NAME_MAX>,
    /// Where it starts on the session's timeline; `None` where nothing tells when it was recorded.
    pub start: Option<SessionTime>,
    /// When it started, after the Unix epoch in UTC; `None` where that is not known.
    pub began: Option<Nanos<i64>>,
    /// From its first item to the end of its last.
    pub length: Nanos<i64>,
}
