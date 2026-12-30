//! Decoders and analyses that are programs of their own (DEC-7): how one is started over a track, and how its results are
//! listed.

use crate::{JobId, ResultLane};
use sw_api_types::{TimeRange, TrackRef};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

/// Most results of programs a session keeps: a part per run of each lane (TL-244).
pub const PROGRAMMED_MAX: usize = 64;
/// Longest id of a program, in bytes.
pub const PROGRAM_ID_MAX: usize = 128;
/// Longest id of one of the decoders and analyses a program holds, in bytes.
pub const PIPELINE_ID_MAX: usize = 128;
/// Longest version of a program, in bytes.
pub const PROGRAM_VERSION_MAX: usize = 64;
/// Longest settings of a program's run, in bytes of JSON: they fit the result's recipe in the project.
pub const PROGRAM_SETTINGS_MAX: usize = 512;
/// Most tracks one run of a program makes.
pub const PROGRAM_TRACKS_MAX: usize = 32;

/// How a program is run over a track: which one, which of its decoders and analyses, and with which settings.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ProgrammedSettings<'i> {
    /// The program's id, as `offers` names it: one that a person allowed on this PC.
    pub program: MaxLen<&'i str, PROGRAM_ID_MAX>,
    /// The decoder or analysis of it to run, by its id.
    pub pipeline: MaxLen<&'i str, PIPELINE_ID_MAX>,
    /// An object of JSON by settings group and field: `{"uart": {"baud": 115200}}`; what it leaves out has its default,
    /// and empty is every default.
    pub settings: MaxLen<&'i str, PROGRAM_SETTINGS_MAX>,
}

/// A part of the lane of a program: its input, its settings, its job and the tracks it made.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ProgrammedInfo<'i> {
    /// The track it reads, the only one the program is given.
    pub input: TrackRef,
    /// Which of the program lanes of `input`'s track it is a part of (TL-249).
    pub lane: ResultLane,
    /// Which program, with which settings.
    pub settings: ProgrammedSettings<'i>,
    /// The version of the program it was made with; empty while it holds nothing made with these settings.
    pub version: MaxLen<&'i str, PROGRAM_VERSION_MAX>,
    /// The job that fills it: `session.jobs.one` tells how far it got, or why the program ended. `None` for a result
    /// found again in an opened project.
    pub job: Option<JobId>,
    /// Values and items written, over all its tracks.
    pub written: Count<Item, u64>,
    /// The span of session time it reads alone, a span analysis's (TL-255); `None` for one over every run whole.
    pub span: Option<TimeRange>,
    /// Its first track, which names the result: `keep` and `recompute` take it.
    pub output: TrackRef,
    /// The other tracks it made, in the program's order; all are of `output`'s run.
    pub more: MaxLen<RefVec<'i, TrackRef>, PROGRAM_TRACKS_MAX>,
}
