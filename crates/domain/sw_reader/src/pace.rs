//! How long an item is in effect: when the next one is due, and where samples are missing after it.

use crate::source::TrackItems;
use crate::{PlacedItem, TrackReader};
use core::ops::Range;
use eventfull_store::StoreError;
use sw_capture::Tick;
use ww_si::Count;
use ww_si::units::Item;

/// How many steps before an item tell the pace of items that come at times of their own.
const PACE_STEPS_MAX: Count<Item, u64> = Count::new(8);

impl TrackReader<'_> {
    /// When the item after `held` is due: a period on for a sample, else the longest of the last steps on. `None` for
    /// an item with none before it.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read the track.
    pub fn due(&self, held: &PlacedItem) -> Result<Option<Tick>, StoreError> {
        let Some(main) = &self.track.main else { return Ok(None) };
        if main.period().is_some() {
            return Ok(Some(held.end));
        }
        let at = main.lower_bound(self.own_ceil(held.start))?;
        let mut before = None;
        let mut longest = None;
        for position in at.saturating_sub(PACE_STEPS_MAX.get())..=at {
            let Some(start) = main.start(position)? else { break };
            longest = longest.max(before.map(|before| start.saturating_sub(before)));
            before = Some(start);
        }
        let longest = longest.filter(|step| *step > 0);
        Ok(longest.map(|step| Tick(held.start.0.saturating_add(step))))
    }

    /// Where samples are missing after the sample `held`: from it to the next one, when that comes more than half a
    /// period late. `None` for one the next follows, for the last one, and for events.
    pub fn missing_after(&self, held: &PlacedItem) -> Option<Range<Tick>> {
        let Some(TrackItems::Series(series)) = &self.track.main else {
            return None;
        };
        let steps = series.steps();
        let after = self.own_ceil(held.start).checked_add(1)?;
        let next = self.session(steps.get(steps.lower_bound(after))?.start);
        let slack = held.end.0.saturating_sub(held.start.0) / 2;
        (next.0 > held.end.0.saturating_add(slack)).then_some(held.start..next)
    }
}
