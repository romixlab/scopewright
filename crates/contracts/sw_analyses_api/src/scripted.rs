//! Analyses and decoders written as scripts (SCR-4, DEC-6): how an analysis script is started and listed, and how fast
//! an attached decoder decodes.

use crate::{JobId, ResultLane};
use sw_api_types::{TimeRange, TrackRef};
use sw_script_api::{ScriptId, ScriptRevision};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

/// Most script results a session keeps: a part per run of each lane (TL-244).
pub const SCRIPTED_MAX: usize = 64;
/// Longest settings of an analysis script, in bytes of JSON: they fit the result's recipe in the project.
pub const SCRIPT_SETTINGS_MAX: usize = 512;
/// Most tracks one run of an analysis script makes.
pub const SCRIPT_TRACKS_MAX: usize = 32;

/// How an analysis script is run: which one, and the values its `settings` take in place of those it names.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ScriptedSettings<'i> {
    /// The script, one used as an analysis.
    pub script: ScriptId,
    /// An object of JSON, a value per setting: `{"rail": "3.3 V"}`; empty: those the script names itself.
    pub settings: MaxLen<&'i str, SCRIPT_SETTINGS_MAX>,
}

/// A part of the lane of an analysis script: its input, its settings, its job and the tracks it made.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ScriptedInfo<'i> {
    /// The track it reads.
    pub input: TrackRef,
    /// Which of the script lanes of `input`'s track it is a part of (TL-249).
    pub lane: ResultLane,
    /// Which script, with which settings.
    pub settings: ScriptedSettings<'i>,
    /// The revision of the text it was made with: an older one than the script's now makes it stale.
    pub revision: ScriptRevision,
    /// The job that fills it: `session.jobs.one` tells how far it got, or the script's error with its line. `None` for
    /// a result found again in an opened project.
    pub job: Option<JobId>,
    /// Values and items written so far, over all its tracks.
    pub written: Count<Item, u64>,
    /// The span of session time it reads alone, a span analysis's (TL-255); `None` for one over every run whole.
    pub span: Option<TimeRange>,
    /// Its first track, which names the result: `keep` and `recompute` take it.
    pub output: TrackRef,
    /// The other tracks it made, in the order the script made them; all are of `output`'s run.
    pub more: MaxLen<RefVec<'i, TrackRef>, SCRIPT_TRACKS_MAX>,
}
