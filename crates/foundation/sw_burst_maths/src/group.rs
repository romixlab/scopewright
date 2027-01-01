//! Groups of bursts that are alike.

use crate::features::{Feature, Points};
use crate::place::{Placed, place};
use crate::split::Cuts;
use crate::tree::Tree;
use alloc::vec::Vec;
use exact_units::units::Item;
use exact_units::{Count, Range};

/// The most groups.
pub const GROUPS_MAX: u8 = 32;
/// The most bursts the hierarchy is made of. Of more, as many spread evenly; the others join the groups found.
const TREE_MAX: usize = 4096;
/// The fewest bursts of a group unless said otherwise, and the share of all bursts.
const LEAST: usize = 3;
const LEAST_SHARE: usize = 50;

/// A chosen number of groups.
pub type Chosen = Count<Item, u8, Range<1, { GROUPS_MAX as i64 }>>;
/// A chosen least number of bursts in a group.
pub type Least = Count<Item, u16, Range<2, 1000>>;

/// What is asked of the groups.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroupsAsked {
    /// How many; None: as many as lie clearly apart.
    pub groups: Option<Chosen>,
    /// The fewest bursts of a group; None: 3, or one in 50 where that is more.
    pub least: Option<Least>,
    /// The greatest distance of a burst to its group, in units of the group's spread; farther ones are in none.
    pub reach: f64,
}

impl Default for GroupsAsked {
    fn default() -> Self {
        Self { groups: None, least: None, reach: 3.5 }
    }
}

/// The groups of bursts.
#[derive(Debug, Clone, PartialEq)]
pub struct Groups {
    /// The group of each burst in order; None for one that belongs to none.
    pub placed: Vec<Option<Placed>>,
    /// The number of bursts of each group, the first group first.
    pub sizes: Vec<Count<Item, u32>>,
    /// The bursts that lack a feature, and so belong to none.
    pub lacking: Count<Item, u32>,
}

/// Why bursts cannot be compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupError {
    /// No feature to compare by.
    NoFeature,
    /// The features are of different numbers of bursts.
    Uneven,
    /// The reach is no number above 0.
    Reach,
}

impl core::fmt::Display for GroupError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::NoFeature => "there is no feature to compare the bursts by",
            Self::Uneven => "the features are of different numbers of bursts",
            Self::Reach => "the greatest distance must be above 0",
        })
    }
}

impl core::error::Error for GroupError {}

/// The groups of the bursts that `features` tell of.
///
/// # Errors
///
/// [GroupError] where they cannot be compared. Too few bursts for a group are no error: none has one.
pub fn group(features: &[Feature], asked: &GroupsAsked) -> Result<Groups, GroupError> {
    let bursts = features.first().ok_or(GroupError::NoFeature)?.values.len();
    if features.iter().any(|feature| feature.values.len() != bursts) {
        return Err(GroupError::Uneven);
    }
    if !(asked.reach.is_finite() && asked.reach > 0.0) {
        return Err(GroupError::Reach);
    }
    let fewest = |compared: usize| asked.least.map_or_else(|| LEAST.max(compared / LEAST_SHARE), |least| usize::from(least.get()));
    let all = Points::of(features, bursts, fewest);
    let compared = all.points.len();
    let wanted = asked.groups.map(|groups| usize::from(groups.get()));
    let least = fewest(compared);
    let found = first_groups(&all, wanted, least);
    let placed = place(&all, &found, (asked.reach, least), bursts);
    let mut sizes: Vec<Count<Item, u32>> = Vec::new();
    for number in (1..=GROUPS_MAX).take_while(|number| usize::from(*number) <= found.len()) {
        let own = placed.iter().flatten().filter(|placed| placed.group.get() == number);
        sizes.push(counted(own.count()));
    }
    sizes.retain(|size| size.get() > 0);
    Ok(Groups { placed, sizes, lacking: counted(bursts - compared) })
}

/// The groups the hierarchy gives, the places of their points.
fn first_groups(all: &Points, wanted: Option<usize>, least: usize) -> Vec<Vec<usize>> {
    let many = all.points.len();
    let taken = many.min(TREE_MAX);
    // evenly spread over all of them, each once
    let picked: Vec<usize> = (0..taken).map(|at| at * many / taken.max(1)).collect();
    let points: Vec<&[f64]> = picked.iter().filter_map(|at| all.points.get(*at)).map(|(_, point)| point.as_slice()).collect();
    let tree = Tree::of(&points, &all.weights);
    let scaled = (least * taken).div_ceil(many.max(1)).max(2);
    let cuts = Cuts::of(&tree, scaled, usize::from(GROUPS_MAX));
    let groups = match wanted {
        Some(wanted) => cuts.into_groups(wanted),
        None => cuts.proposed(&points, &all.weights),
    };
    let back = |group: Vec<usize>| group.into_iter().filter_map(|at| picked.get(at).copied()).collect();
    groups.into_iter().map(back).collect()
}

fn counted(many: usize) -> Count<Item, u32> {
    Count::new(u32::try_from(many).unwrap_or(u32::MAX))
}
