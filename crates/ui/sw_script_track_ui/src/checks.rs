//! The checks of a span: the entries of its menu that put one, and what each found, in the lane.
// TODO(SCR-13): none of it yet.

use crate::track::Ask;
use eventfull_timeline::widget::LaneAction;
use sw_api::Caller;
use sw_api_types::{TimeRange, TrackRef};
use sw_commands::Commands;
use sw_script_api::ScriptId;

/// What a check asks of its stretch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(dead_code, reason = "TODO(SCR-13): the menu of a selected span makes them")]
pub(crate) enum CheckKind {
    /// It stays between two limits.
    Limits,
    /// It reaches a level within a time.
    Rise,
    /// Its spread stays below a value.
    Quiet,
    /// It has so many edges.
    Count,
    /// What an analysis script of the project asks.
    Script(ScriptId),
}

/// The entries that check the selected `span` of `tracks`.
pub(crate) const fn offered(_commands: &Commands, _span: Option<TimeRange>, _tracks: &[TrackRef]) -> Vec<LaneAction> {
    Vec::new()
}

/// What `id` of the menu of the selected `span` chose, if it is of [offered].
pub(crate) const fn chosen(_id: &str, _span: TimeRange) -> Option<Ask> {
    None
}

/// The script of a check of `kind`, made in the project where it is not there yet.
#[expect(clippy::unused_async, reason = "TODO(SCR-13): it makes the script of an example")]
pub(crate) async fn script_of(_api: &Caller, kind: CheckKind) -> Result<ScriptId, String> {
    match kind {
        CheckKind::Script(script) => Ok(script),
        _ => Err("this version has no script for this check".to_owned()),
    }
}
