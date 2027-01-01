//! A burst with its decay and its group (TL-388): a span item over the burst it was read from.
//!
//! The track is a result of the bursts of a series. What was not found is absent: a burst that does not decay has no decay
//! time but the reason, and one that is like no others has no group.

use ww_api::prelude::*;
use ww_si::exact_units::prefix::One;
use ww_si::exact_units::units::{Hertz, Item, Ratio, Second, Times};
use ww_si::exact_units::{Fixed, IndexFrom1};

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const GROUPED_BURST_PATH: &str = "burst_group::GroupedBurst";

/// A burst, how it decays and which of the groups of its track it is in.
///
/// Its duration is its span. The values are of the one channel its bursts were found in, at full scale 1.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct GroupedBurst {
    /// The time from its start to its end.
    pub length: Fixed<Second, One, f32>,
    /// The largest distance of a sample from the level before the burst.
    pub peak: Fixed<Ratio, One, f32>,
    /// From its start to its peak.
    pub rise: Fixed<Second, One, f32>,
    /// The square of the signal's distance from that level, integrated over the burst.
    pub energy: Fixed<Times<Ratio, Second>, One, f32>,
    /// The time in which its envelope falls to 1/e after the peak; the shorter of the two where there are two.
    pub decay: Option<Fixed<Second, One, f32>>,
    /// The standard error of `decay`.
    pub decay_error: Option<Fixed<Second, One, f32>>,
    /// The longer decay time where the envelope has two.
    pub second_decay: Option<Fixed<Second, One, f32>>,
    /// The standard error of `second_decay`.
    pub second_decay_error: Option<Fixed<Second, One, f32>>,
    /// The share of the envelope's variance that the decay explains, 1 for all of it.
    pub quality: Option<Fixed<Ratio, One, f32>>,
    /// Why there is no decay; `None` where there is one.
    pub no_decay: Option<NoDecayWhy>,
    /// The frequency it rings at; `None` where it does not ring.
    pub frequency: Option<Fixed<Hertz, One, f32>>,
    /// From the start of the burst before it to its own; to the next one's for the first. `None` for a single burst.
    pub spacing: Option<Fixed<Second, One, f32>>,
    /// Its group, 1 the largest; `None` for a burst that is in none.
    pub group: Option<IndexFrom1<Item, u8>>,
    /// Its distance to the middle of its group, 1 the usual distance there.
    pub distance: Option<Fixed<Ratio, One, f32>>,
}

/// Why a burst has no decay.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum NoDecayWhy {
    /// It does not stand out from what was before it.
    Silent,
    /// Too few samples are after its peak.
    Short,
    /// Its level stays or grows.
    Steady,
    /// It falls, but not as an exponential.
    Irregular,
    /// Its samples are not there, or not all.
    Missing,
    /// It is longer than is read of one burst.
    Long,
}
