//! The band of an entry over a span, and the entries of a selected span's menu that put one.
// TODO(SCR-13): none of it yet.

use crate::track::Ask;
use eventfull_timeline::widget::LaneAction;
use sw_api_types::{TimeRange, TrackRef};
use sw_commands::Commands;

/// The entries that put a script over the selected `span`; `tracks` are those selected.
pub(crate) const fn offered(_commands: &Commands, _span: Option<TimeRange>, _tracks: &[TrackRef]) -> Vec<LaneAction> {
    Vec::new()
}

/// What `id` of the menu of the selected `span` chose, if it is of [offered].
pub(crate) const fn chosen(_id: &str, _span: TimeRange) -> Option<Ask> {
    None
}
