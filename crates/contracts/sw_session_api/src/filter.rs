//! A filter on a numeric field of events (TL-17, TL-263): the field's path and the range it passes in. A rate counts
//! the events that pass; a filter track holds them.

use ww_api::prelude::*;

/// Longest path of a filter's field, in bytes.
pub const FIELD_PATH_MAX: usize = 128;
/// Most names of a filter's field path.
pub const FIELD_NAMES_MAX: usize = 16;

/// A numeric field of the input's events and the range it passes in: a burst's peak over 0.01 of full scale.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct FieldFilter<'i> {
    /// The field's path from the event's type, its names joined by dots: `peak`, `header.length`. A field of a quantity
    /// type is read in its unit without a prefix: a burst's peak as a ratio of full scale, its rise in seconds.
    pub field: MaxLen<&'i str, FIELD_PATH_MAX>,
    /// An event passes only when its field is over this; `None`: no lower bound.
    pub above: Option<f64>,
    /// An event passes only when its field is under this; `None`: no upper bound.
    pub below: Option<f64>,
}

#[cfg(feature = "std")]
impl FieldFilterOwned {
    /// Why the filter is refused; `None` when it is taken.
    #[must_use]
    pub fn refused(&self) -> Option<&'static str> {
        filter_refused(&self.field, [self.above, self.below])
    }
}

/// Why a filter on `field` with bounds `[above, below]` is refused.
fn filter_refused(field: &str, bounds: [Option<f64>; 2]) -> Option<&'static str> {
    if bounds.iter().all(Option::is_none) || bounds.iter().flatten().any(|b| !b.is_finite()) {
        return Some("the filter has a finite bound, at least one");
    }
    if let [Some(above), Some(below)] = bounds
        && below <= above
    {
        return Some("the filter's upper bound is over its lower one");
    }
    let names = field.split('.');
    if names.clone().count() > FIELD_NAMES_MAX || names.clone().any(str::is_empty) {
        return Some("the filter's field is 1 to 16 names joined by dots");
    }
    None
}

