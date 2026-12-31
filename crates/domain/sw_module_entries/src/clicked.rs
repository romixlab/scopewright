//! What a module is told of what was clicked (DATA-26): kinds, spans, columns and counts, and never a name of a track, a table,
//! a file or the project.

use crate::fits::{element_of, item_type};
use eventfull_call_api::ClickedOwned;
use eventfull_call_host::{CallOff, selection};
use eventfull_module_api::{FitsOwned, ItemTypeOwned};
use eventfull_time::{Clock, TickSpan};
use ww_tape::{TrackDefOwned, TrackKindOwned};

/// The kind of the track of the definition `def`. One that states no type, or no wire line of it, has an empty list.
fn kind_of(def: &TrackDefOwned) -> FitsOwned {
    match &def.kind {
        TrackKindOwned::Series(_) => FitsOwned::Series { elements: element_of(&def.items).into_iter().collect() },
        _ => {
            let stated = item_type(&def.items).and_then(|item| {
                let wire = item.wire.clone()?;
                Some(ItemTypeOwned {
                    crate_id: item.krate.crate_id.clone(),
                    path: item.path.clone(),
                    wire,
                })
            });
            FitsOwned::Events { types: stated.into_iter().collect() }
        }
    }
}

/// The lane of the track of the definition `def`.
#[must_use]
pub fn on_lane(def: &TrackDefOwned) -> ClickedOwned {
    ClickedOwned::Lane { track: kind_of(def) }
}

/// The span `selected` on the lane of the track of the definition `def`; it counts on `clock`, that of the session.
///
/// # Errors
///
/// The clock counts no time that a module could read.
pub fn on_span(def: &TrackDefOwned, selected: TickSpan, clock: &Clock) -> Result<ClickedOwned, CallOff> {
    selection(kind_of(def), &[selected], clock.key(), clock, None)
}
