//! The comment on an area away from the timeline: the time proposed for it and where that comes from (TL-364).

use sw_api_types::TimeFrom;

/// Where the proposed time comes from, as the composer says it.
pub fn said(from: TimeFrom) -> &'static str {
    match from {
        TimeFrom::Drawing => "from the part of the timeline you drew over",
        TimeFrom::Told => "from the rows you drew around",
        TimeFrom::Cursor => "where the cursor stands",
        TimeFrom::Shown => "the middle of what the timeline shows",
        TimeFrom::Picked => "as you picked it",
        TimeFrom::Unknown(_) => "",
    }
}
