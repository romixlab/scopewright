//! What a link leads to, for the reads of tracks (AI-35).

use super::{Look, linked};
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{ItemRef, LookupError, SourceRefOwned, TargetOwned, TimeRange, TrackRef};
use sw_view_api::LinkId;
use ww_si::Count;
use ww_si::units::Item;

/// What a link leads to.
pub(crate) enum Led {
    /// Every track of a source.
    Source(SourceRefOwned),
    /// `count` items in a row.
    Items { first: ItemRef, count: Count<Item, u32> },
    /// A time and the tracks and items it is on, none for a time alone.
    Place {
        range: TimeRange,
        tracks: Vec<TrackRef>,
        items: Vec<ItemRef>,
    },
}

/// Where link `link` of `session` leads.
///
/// # Errors
///
/// [LookupError] for a number not given, and for a target that is gone.
pub(crate) fn led(process: &Process, session: &Arc<Session>, link: LinkId) -> Result<Led, LookupError> {
    let target = linked(process, session.id, link).ok_or(LookupError::UnknownEntry)?.target;
    let look = Look::new(process, Arc::clone(session));
    match target {
        TargetOwned::Source(source) => Ok(Led::Source(source)),
        TargetOwned::Item(first) => Ok(Led::Items { first, count: Count::new(1) }),
        TargetOwned::Items { first, count } => Ok(Led::Items { first, count }),
        other => {
            let spot = look.spot(&other)?;
            Ok(Led::Place { range: spot.range, tracks: spot.tracks, items: spot.items })
        }
    }
}
