//! Tables made from a span of a track: its events, its samples, a histogram, a spectrum (DATA-7).
//!
//! What reads the track is `sw_derived`'s. Here is what such a table keeps of how it came to be ([made_from]), which recordings
//! show on a track ([shown]), and what does not depend on tracks: the [Bins] of a histogram and the names of columns.

use crate::import::{unlike, without_unseen};
use eventfull_core::{RunId, TrackId, TypedItemOwned};
use eventfull_dataset::NAME_BYTES_MAX;
use eventfull_store::{Store, StoreError};
use eventfull_time::{Tick, TickSpan};
use std::collections::{HashMap, HashSet};
use sw_items::ITEMS_CRATE;
use sw_items::derived_table::{DERIVED_SHOWN_MAX, DERIVED_TABLE_PATH, DerivedShown, DerivedTableOwned};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Most bins of a histogram: more rows than a plot has points for tell nothing more.
pub const HISTOGRAM_BINS_MAX: Count<Item, u32> = Count::new(65_536);

/// How the table with its cells in `run` was made from a track; `None` for one that was not.
#[must_use]
pub fn made_from(store: &Store, run: RunId) -> Option<DerivedTableOwned> {
    of_item(&store.run_record(run).ok()?.application?)
}

/// What `item`, that of a run's record, says of how a table was made from a track; `None` for another item.
#[must_use]
pub fn of_item(item: &TypedItemOwned) -> Option<DerivedTableOwned> {
    let is_one = item.ty.krate.crate_id == ITEMS_CRATE && item.ty.path == DERIVED_TABLE_PATH;
    is_one.then(|| DerivedTableOwned::from_ww_bytes_owned(&item.value).ok()).flatten()
}

/// `made` as the record of the table's run keeps it; `None` for one too long to be written.
#[must_use]
pub fn item_of(made: &DerivedTableOwned) -> Option<TypedItemOwned> {
    let value = made.to_ww_bytes_owned().ok()?;
    Some(TypedItemOwned { ty: sw_items::type_ref_owned(DERIVED_TABLE_PATH), value })
}

/// The recordings that show on a track, in order of time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    /// The first of them, at most [DERIVED_SHOWN_MAX].
    pub first: MaxLen<Vec<DerivedShown>, DERIVED_SHOWN_MAX>,
    /// How many stretches come after these.
    pub left_out: Count<Item, u32>,
    /// From the first time to the last, on the track's clock; `None` where nothing shows.
    pub reach: Option<TickSpan>,
}

/// Which recordings give the track `track` over `span`, or over all of it, each no further than its items reach. A time of
/// `span` is one of the track's clock.
///
/// # Errors
///
/// The timeline of `store` does not read.
pub fn shown(store: &Store, track: TrackId, span: Option<TickSpan>) -> Result<Shown, StoreError> {
    let timeline = store.timeline()?;
    let lane = timeline.track(track)?;
    let all = span.or_else(|| TickSpan::new(Tick(i64::MIN), Tick(i64::MAX)));
    let mut reaches: HashMap<RunId, Option<TickSpan>> = HashMap::new();
    let mut stretches = Vec::new();
    let mut shown = Shown::default();
    for part in all.map(|all| lane.coverage(all)).unwrap_or_default() {
        let Some(owner) = part.owner else { continue };
        let reach = *reaches.entry(owner.run).or_insert_with(|| {
            // a run that does not read, or counts by another clock, shows wherever the lane says so
            let reach = timeline.run_extent(owner.run, track).ok().flatten()?;
            (Some(reach.clock) == lane.clock).then_some(reach.span)
        });
        let Some(there) = reach.map_or(Some(part.span), |reach| reach.intersect(part.span)) else {
            continue;
        };
        shown.reach = Some(shown.reach.map_or(there, |all| all.hull(there)));
        if stretches.len() < DERIVED_SHOWN_MAX {
            let (first, last) = (Nanos::new(there.start().0), Nanos::new(there.end().0));
            stretches.push(DerivedShown { run: owner.run, first, last });
        } else {
            shown.left_out = Count::new(shown.left_out.get().saturating_add(1));
        }
    }
    shown.first = MaxLen::new(stretches).expect("no more were taken");
    Ok(shown)
}

/// `names` as the columns of one table may have them: with nothing that is not seen, not too long, and each unlike the others.
#[must_use]
pub fn column_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let (mut taken, mut numbers) = (HashSet::new(), HashMap::new());
    let each = names.into_iter().map(|name| {
        let name = without_unseen(name);
        let start = name.get(..name.floor_char_boundary(NAME_BYTES_MAX)).unwrap_or_default();
        let name = unlike(start.trim_end(), &taken, &mut numbers);
        taken.insert(name.clone());
        name
    });
    each.collect()
}

/// The numbers a histogram is made of, before its bins are known.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spread {
    /// The least and the most of them; `None` before the first.
    ends: Option<(f64, f64)>,
}

impl Spread {
    /// Takes `value` in, and answers whether it counts: one that is not finite lies in no bin.
    pub fn add(&mut self, value: f64) -> bool {
        if value.is_finite() {
            let (least, most) = self.ends.unwrap_or((value, value));
            self.ends = Some((least.min(value), most.max(value)));
        }
        value.is_finite()
    }

    /// `bins` bins of one width from the least to the most, for `lists` lists of numbers; one bin where all numbers are the
    /// same. `None` without a number.
    ///
    /// # Panics
    ///
    /// For no bin at all.
    #[must_use]
    pub fn bins(self, bins: Count<Item, u32>, lists: usize) -> Option<Bins> {
        assert!(bins.get() > 0, "a histogram has a bin");
        let (least, most) = self.ends?;
        let bins = if least < most { bins.get() } else { 1 };
        Some(Bins { least, most, bins, counts: vec![vec![0; bins as usize]; lists] })
    }
}

/// The bins of a histogram. One takes the numbers from its low edge up to its high edge, the last one also the most.
#[derive(Debug, Clone, PartialEq)]
pub struct Bins {
    least: f64,
    most: f64,
    bins: u32,
    /// How many numbers of each list fell in each bin.
    counts: Vec<Vec<u64>>,
}

impl Bins {
    /// The edge below bin `at`; that of the number of bins is the high edge of the last.
    #[must_use]
    pub fn edge(&self, at: u32) -> f64 {
        if at >= self.bins {
            return self.most;
        }
        // no difference of the two: it may be past the greatest number
        let along = f64::from(at) / f64::from(self.bins);
        (self.least * (1.0 - along) + self.most * along).clamp(self.least, self.most)
    }

    /// Counts `value` of the list `list`. One outside the bins, or not finite, counts nowhere.
    pub fn count(&mut self, list: usize, value: f64) {
        if !(self.least..=self.most).contains(&value) {
            return;
        }
        // the last edge that is not above it
        let (mut from, mut to) = (0, self.bins);
        while to - from > 1 {
            let middle = from.midpoint(to);
            if self.edge(middle) <= value { from = middle } else { to = middle }
        }
        if let Some(count) = self.counts.get_mut(list).and_then(|counts| counts.get_mut(from as usize)) {
            *count += 1;
        }
    }

    /// The low edges, the high edges, and how many fell in for each list, a cell per bin.
    #[must_use]
    pub fn rows(self) -> (Vec<f64>, Vec<f64>, Vec<Vec<u64>>) {
        let low = (0..self.bins).map(|at| self.edge(at)).collect();
        let high = (1..=self.bins).map(|at| self.edge(at)).collect();
        (low, high, self.counts)
    }
}
