//! Reads what the finished result of a check says from its run.

use crate::check_said::Said;
use crate::host::TrackHost;
use sw_analyses_api::ScriptedInfoOwned;
use sw_capture::eventfull_store::Store;
use sw_capture::{RunId, TrackId};
use sw_items::script::ScriptItemOwned;
use sw_scripts::ScriptedSession as _;
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_si::Count;
use ww_si::units::Item;

/// Most items of a track of a result that are read: the count of places stops there.
const ITEMS_READ_MAX: Count<Item, u64> = Count::new(10_000);

/// What the finished result `part` says.
///
/// # Errors
///
/// Why its run or its input does not read.
pub(super) fn read<H: TrackHost>(session: &H::Session, part: &ScriptedInfoOwned) -> Result<Said, String> {
    let said = read_items::<H>(session, part)?;
    Ok(Said { has_data: has_data::<H>(session, part)?, ..said })
}

/// The items with a verdict on the tracks of `part`.
fn read_items<H: TrackHost>(session: &H::Session, part: &ScriptedInfoOwned) -> Result<Said, String> {
    let store = session.tapes().captures().store().clone();
    let tracks = std::iter::once(&part.output).chain(part.more.iter()).map(|track| track.track);
    said_on(&store, part.output.run, tracks)
}

/// What the items on `tracks` of the closed run `run` say, those that came late among them.
fn said_on(store: &Store, run: RunId, tracks: impl Iterator<Item = TrackId>) -> Result<Said, String> {
    let held = store.read_joined(run).map_err(|error| error.to_string())?;
    let mut said = Said::default();
    for track in tracks {
        if held.run().chain_of(track).series_timeline(track).is_ok() {
            // values the script made hold no verdict
            continue;
        }
        let reads = held.events(track).map_err(|error| error.to_string())?;
        let items = reads.iter_items(0..reads.end().min(ITEMS_READ_MAX.get()));
        for item in items.map_err(|error| error.to_string())? {
            let item = item.map_err(|error| error.to_string())?;
            let shown = ScriptItemOwned::from_ww_bytes_owned(&item.payload).map_err(|error| format!("{error:?}"))?;
            said.take(item.start, &shown);
        }
    }
    Ok(said)
}

/// Whether the track `part` read holds a sample in its span.
fn has_data<H: TrackHost>(session: &H::Session, part: &ScriptedInfoOwned) -> Result<bool, String> {
    let store = session.tapes().captures().store().clone();
    let held = store.read_run(part.input.run).map_err(|error| error.to_string())?;
    let read = held.chain_of(part.input.track).series_timeline(part.input.track);
    let (timeline, _damaged) = read.map_err(|error| error.to_string())?;
    let (start, end) = match part.span {
        Some(span) => super::ticks::<H>(session, part.input, span).ok_or("its recording has no place on the timeline")?,
        None => (i64::MIN, i64::MAX),
    };
    let holds = timeline.stretches().iter().any(|stretch| {
        let tick = |item: u64| stretch.grid.tick(timeline.period(), item.into());
        let (mut low, mut high) = (stretch.first_item.get(), stretch.end_item.get());
        let last = high;
        // the first sample at `start` or later
        while low < high {
            let middle = low.midpoint(high);
            if tick(middle).is_some_and(|at| at < start) {
                low = middle.saturating_add(1);
            } else {
                high = middle;
            }
        }
        low < last && tick(low).is_some_and(|at| at < end)
    });
    Ok(holds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check_said::summed;
    use sw_capture::ClockPlace;
    use sw_items::script::{SCRIPT_ITEM_PATH, Verdict};
    use sw_late_testkit::{LateTrack, of_items};
    use sw_script_api::CheckFoundOwned;
    use wire_weaver::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_api::prelude::MaxLen;

    fn item(verdict: Verdict) -> Vec<u8> {
        let item = ScriptItemOwned {
            title: MaxLen::new("limit".to_owned()).expect("short"),
            verdict,
            values: MaxLen::new(Vec::new()).expect("none"),
            bytes: MaxLen::new(Vec::new()).expect("none"),
        };
        item.to_ww_bytes_owned().expect("an item encodes")
    }

    #[test]
    fn a_place_that_is_bad_counts_though_its_item_came_late() {
        let mut made = LateTrack::new(&of_items(SCRIPT_ITEM_PATH));
        made.push(10, &item(Verdict::Ok));
        made.push(30, &item(Verdict::Bad));
        made.push_late(20, &item(Verdict::Bad));
        let made = made.close();
        let said = said_on(made.captures.store(), made.run, std::iter::once(made.track)).expect("the result reads");
        let CheckFoundOwned::Bad { count, first, .. } = summed(&[(said, ClockPlace::SESSION)]) else {
            panic!("two places are bad")
        };
        assert_eq!((count.get(), first.raw()), (2, 20));
    }
}
