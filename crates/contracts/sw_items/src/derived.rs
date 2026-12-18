//! The recipe of a derived track, as a user item of the project: the producer, its settings and the input that make
//! it again, and whether the project holds its data.
//!
//! A derived track is the result of an analysis run as a job: a spectrogram, bursts, a rate. The item is about the
//! whole project, without anchors; one item per result, put again at every save and deleted when the result is
//! dropped. A project opened later finds each result again by its recipe and computes the ones whose data it lacks
//! with the same producer and settings. The payload is a [Derived] in shrink_wrap bytes.

use eventfull_core::{RunId, TrackId};
use ww_api::prelude::*;

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE): `sw_items::Derived`.
pub const DERIVED_PATH: &str = "Derived";

/// Longest id of a producer, in bytes.
pub const PRODUCER_MAX: usize = 64;

/// Most bytes of a producer's settings.
pub const SETTINGS_MAX: usize = 1024;

/// The recipe of one derived track, as the project stores it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Derived<'i> {
    /// The eventfull producer that computes it, as its run's record names it: "eventfull_spectrogram".
    pub producer: MaxLen<&'i str, PRODUCER_MAX>,
    /// The producer's settings in shrink_wrap bytes, as its run's record holds them.
    pub settings: MaxLen<RefVec<'i, u8>, SETTINGS_MAX>,
    /// The run of the track it reads.
    pub input_run: RunId,
    /// The track it reads.
    pub input_track: TrackId,
    /// The run it was written to.
    pub run: RunId,
    /// How much of it the project holds.
    pub data: DerivedData,
}

/// How much of a derived track's data the project holds.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum DerivedData {
    /// All of it: its run was whole when saved.
    Whole,
    /// What was computed before the save: its job still ran. Opened again, it is computed anew.
    Part,
    /// None: its kind's save setting left it out. Opened again, it is computed anew.
    NotSaved,
}
