//! A test bench over a span: the entry of a selected span's menu that starts it, and the strip that says how it goes.
// TODO(SCR-13): none of it yet.

use crate::track::Ask;
use eventfull_timeline::widget::LaneAction;
use sw_api_types::{TimeRange, TrackRef};
use sw_commands::Commands;

/// The entry that runs the scripts of the selected `span` on the bench; `tracks` are those selected.
pub(crate) const fn offered(_commands: &Commands, _span: Option<TimeRange>, _tracks: &[TrackRef]) -> Vec<LaneAction> {
    Vec::new()
}

/// What `id` of the menu of the selected `span` chose, if it is of [offered].
pub(crate) const fn chosen(_id: &str, _span: TimeRange) -> Option<Ask> {
    None
}
