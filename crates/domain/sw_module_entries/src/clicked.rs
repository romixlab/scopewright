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
                let wire = item.wire?;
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

#[cfg(test)]
mod tests {
    use super::on_span;
    use eventfull_call_api::ClickedOwned;
    use eventfull_time::{Tick, TickSpan};
    use std::num::{NonZeroU16, NonZeroU32};
    use sw_capture::{Captures, SeriesTrack};
    use sw_session_clock::SessionClock;
    use ww_si::Magnitude;
    use ww_si::exact_units::Ratio64;

    #[test]
    fn a_span_is_told_with_its_kind_and_times_and_no_name() {
        let track = SeriesTrack {
            label: "secret current",
            dimensions: &[],
            channels: NonZeroU16::MIN,
            element: ww_tape::Element::F32,
            rate: NonZeroU32::MIN,
            scale: Magnitude::ONE,
        };
        let def = track.def(1, 1, Ratio64::new(1_000_000_000, 1).expect("a ratio"));
        let span = TickSpan::new(Tick(5), Tick(9)).expect("a span");
        let captures = Captures::in_memory(SessionClock::new([7; 16], Tick(0))).expect("a store in memory");
        let told = on_span(&def, span, captures.clock()).expect("the clock of the session");
        assert!(!format!("{told:?}").contains("secret"), "{told:?}");
        let ClickedOwned::Selection { spans, .. } = told else {
            panic!("a selection: {told:?}")
        };
        assert_eq!(spans, [span]);
    }
}
