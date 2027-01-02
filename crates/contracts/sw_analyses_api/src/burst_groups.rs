//! Groups of similar bursts (TL-388): the bursts of a bursts lane, each with its decay, its ring and its group.

use crate::JobId;
use sw_api_types::{TimeRange, TrackRef};
use ww_api::prelude::*;
use ww_si::exact_units::Range;
use ww_si::exact_units::prefix::Centi;
use ww_si::exact_units::units::Ratio;
use ww_si::units::{Event, Item};
use ww_si::{Count, Fixed};

/// Most results of burst groups a session keeps: a part per run of each lane (TL-244).
pub const BURST_GROUPS_MAX: usize = 64;
/// Most groups that can be asked for.
pub const BURST_GROUP_COUNT_MAX: Count<Item, u8> = Count::new(32);

/// A number of groups to make.
pub type GroupCount = Count<Item, u8, Range<1, 32>>;
/// The fewest bursts of a group.
pub type GroupLeast = Count<Item, u16, Range<2, 1000>>;
/// A distance in percent of the usual distance in a group: 350 is 3.5 times as far.
pub type GroupReach = Fixed<Ratio, Centi, u16, Range<100, 10000>>;

/// How the decay of bursts is fitted and how bursts are put into groups.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct BurstGroupsSettings {
    /// Looks for a second exponential in the decay of a burst; it stays only where the envelope clearly has it.
    pub second: bool,
    /// What bursts are compared by.
    pub by: BurstsAlike,
    /// The sizes that count, where sizes are compared.
    pub sizes: BurstSizes,
    /// How many groups. `None`: as many as lie clearly apart.
    pub groups: Option<GroupCount>,
    /// The fewest bursts that make a group. `None`: 3, or one in 50 where that is more.
    pub least: Option<GroupLeast>,
    /// The greatest distance of a burst to its group; one farther from every group is in none.
    pub reach: GroupReach,
}

/// What bursts are compared by.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = unib32)]
pub enum BurstsAlike {
    /// The sizes that are turned on.
    Sizes,
    /// The shape: the height in eight equal parts of each burst, whatever its length and its peak.
    Shape,
    /// The shape and the sizes that are turned on. The shape counts as much as one size.
    Both,
}

/// The sizes of a burst that count, each by its ratio: twice as long is as far off as half.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct BurstSizes {
    /// Its length.
    pub length: bool,
    /// Its peak.
    pub peak: bool,
    /// Its energy.
    pub energy: bool,
    /// Its decay time. A burst that does not decay is in no group then.
    pub decay: bool,
    /// Its ring frequency. A burst that does not ring is in no group then.
    pub frequency: bool,
    /// The time since the burst before.
    pub spacing: bool,
}

impl BurstGroupsSettings {
    /// The settings a new result starts with: one exponential, bursts compared by length, peak and energy, as many groups
    /// as lie clearly apart, and a burst in none that is more than 3.5 times as far from each group as is usual there.
    pub const DEFAULT: Self = Self {
        second: false,
        by: BurstsAlike::Sizes,
        sizes: BurstSizes {
            length: true,
            peak: true,
            energy: true,
            decay: false,
            frequency: false,
            spacing: false,
        },
        groups: None,
        least: None,
        reach: GroupReach::bounded(350),
    };

    /// Why the settings are refused; `None` when they are taken.
    #[must_use]
    pub fn refused(&self) -> Option<&'static str> {
        let BurstSizes { length, peak, energy, decay, frequency, spacing } = self.sizes;
        let has_size = [length, peak, energy, decay, frequency, spacing].contains(&true);
        match self.by {
            BurstsAlike::Sizes if !has_size => Some("no size is compared: turn one on, or compare the shape"),
            BurstsAlike::Unknown(_) => Some("this version does not know what the bursts are compared by"),
            BurstsAlike::Sizes | BurstsAlike::Shape | BurstsAlike::Both => None,
        }
    }
}

/// A part of a lane of grouped bursts the session made: its input, its settings and the job that fills it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct BurstGroupsInfo {
    /// The bursts track it reads.
    pub input: TrackRef,
    /// Which of the results over `input`'s track it is a part of (TL-249).
    pub lane: crate::ResultLane,
    /// How its bursts are fitted and grouped.
    pub settings: BurstGroupsSettings,
    /// The job that fills it: `session.jobs.one` tells how far it got. `None` for a result found again in an opened
    /// project.
    pub job: Option<JobId>,
    /// Bursts written. They are written once all are measured, so it is 0 until then.
    pub bursts: Count<Event, u64>,
    /// The span of session time it reads alone, a span analysis's (TL-255). `None` for one over every run whole.
    pub span: Option<TimeRange>,
    /// Its events track, a span per burst. Its `tape` is the result's own run, which `session.tapes.list` does not list.
    pub output: TrackRef,
}
