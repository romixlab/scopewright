//! Comparisons (PLAT-32): the projects of several sessions on one timeline, aligned, each with lanes of its own.
//!
//! A comparison is a small project of its own, `<name>.compare.wwt`, with no runs. It attaches the projects it
//! compares, holds their alignment as map segments and keeps the layout of its view. Comments and markers on its
//! ruler, and comments on tracks of two projects, are its own; a marker, a comment or an analysis on the tracks of
//! one project goes into that project, as an unsaved change of its session.

use crate::SESSION_NAME_MAX;
use sw_api_types::{EntryRef, ProjectId, SessionId, SessionTime, TrackRef};
use ww_api::prelude::*;

/// Most projects one comparison compares.
pub const COMPARED_MAX: usize = 8;
/// Longest layout of a comparison's view, in bytes.
pub const LAYOUT_BYTES_MAX: usize = 65_536;
/// The end of a comparison's file name, which `open` and `open_file` know it by.
pub const COMPARE_EXTENSION: &str = "compare.wwt";

/// How a comparison lines up the projects it compares: each project but the first moves onto the first.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum Alignment<'i> {
    /// By the time of day each was recorded at: nothing moves.
    Wall,
    /// By their starts: the first run of each starts where the first project's starts.
    Start,
    /// By a marker in each: one marker of each project, in any order, all at one time.
    Markers {
        /// The markers, one per project.
        markers: MaxLen<RefVec<'i, EntryRef>, COMPARED_MAX>,
    },
    /// By a fit over pairs of events: the items of `other` taken in order against those of `reference`, the first
    /// [FIT_PAIRS_MAX] of each. The project of `other` moves, and stretches where its clock ran at another rate.
    Fit {
        /// An events track of the project the other moves onto.
        reference: TrackRef,
        /// An events track of the project that moves.
        other: TrackRef,
    },
}

/// Most pairs of events a fit takes.
pub const FIT_PAIRS_MAX: usize = 4096;

/// A comparison's view as it was laid out: the bytes of an eventfull `Layout` (crate `eventfull_view`), at the wire
/// version the app reads.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ViewLayout<'i> {
    /// The layout, shrink_wrap bytes.
    pub bytes: MaxLen<RefVec<'i, u8>, LAYOUT_BYTES_MAX>,
}

/// A project a comparison compares.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ComparedProject<'i> {
    /// Its id, which its lanes are kept apart by.
    pub project: ProjectId,
    /// Its file's name without its extension.
    pub name: MaxLen<&'i str, SESSION_NAME_MAX>,
    /// The session that has it open; `None` while none has.
    pub session: Option<SessionId>,
    /// Where its first run starts on the comparison's timeline, lined up; `None` while it has no run placed.
    pub start: Option<SessionTime>,
}

/// What a comparison compares, and how its view was laid out.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Comparison<'i> {
    /// The projects, the one the others move onto first.
    pub projects: MaxLen<RefVec<'i, ComparedProject<'i>>, COMPARED_MAX>,
    /// The layout of its view, as `set_layout` kept it last.
    pub layout: ViewLayout<'i>,
}

/// Why a comparison could not be made or changed.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum CompareError {
    /// A comparison takes two projects or more, each once.
    TooFew,
    /// The session is no comparison.
    NotComparison,
    /// A comparison compares projects, not comparisons.
    Nested,
    /// Two of the projects count one clock: one is a copy of the other, or both were saved before sessions had clocks
    /// of their own.
    SharedClock,
    /// A project has no marker among those named, or two markers are of one project.
    NoMarker,
    /// The tracks have fewer than two events each to pair, or are of one project.
    NoFit,
    /// The layout is no eventfull layout the app reads.
    NotLayout,
}
ww_api::api_error!(CompareError);
