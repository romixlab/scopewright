//! The same band in every table: the one asked for, or those that lie at the same place.

use super::sample::{BandAt, BandFound, Sample};
use crate::hand::unused;
use eventfull_dataset::Unit;
use std::collections::{BTreeMap, BTreeSet};
use sw_data_api::RecipeMatchingOwned;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// Most bands of the summary.
pub(crate) const BANDS_MAX: usize = 64;
/// Most digits behind the point in the name of a band.
const DECIMALS_MAX: usize = 6;

/// A band of the summary: at most one of each table.
#[derive(Debug, Clone)]
pub(crate) struct Group {
    /// What its columns begin with.
    pub(crate) name: String,
    /// Where it is: the place asked for, or the mean of those found.
    pub(crate) place: f64,
    /// The columns its bands are of: that of the places, and that of the values.
    pub(crate) of: (String, String),
    /// The unit of its places and widths.
    pub(crate) across: Unit,
    /// The unit of its heights.
    pub(crate) up: Unit,
    /// The band of each table; `None` where it has none.
    pub(crate) bands: Vec<Option<BandFound>>,
}

/// The bands of all tables.
#[derive(Debug, Default)]
pub(crate) struct Matched {
    pub(crate) groups: Vec<Group>,
    /// The tolerance used, and its unit.
    pub(crate) tolerance: f64,
    pub(crate) across: Unit,
    /// Where each band of a table went, by table.
    of_band: Vec<BTreeMap<BandAt, Went>>,
    /// How many bands lie at no place asked for.
    pub(crate) not_asked: Count<Item, u32>,
    /// How many groups had no room.
    pub(crate) left_out: Count<Item, u32>,
    /// What is to be said of a table, by its place among them.
    pub(crate) notes: Vec<(usize, String)>,
}

/// Where a band went.
#[derive(Debug, Clone, Copy)]
struct Went {
    /// Its group; `None` for one that no group has.
    group: Option<usize>,
    place: f64,
}

/// A band on its way into a group.
#[derive(Clone, Copy)]
struct Placed<'a> {
    table: usize,
    found: &'a BandFound,
    /// Its place in the unit of all.
    place: f64,
}

/// The bands that one group is made of.
struct Part<'a> {
    name: String,
    place: f64,
    members: Vec<Placed<'a>>,
}

impl Matched {
    /// The bands of `samples`, matched as `how` says.
    pub(crate) fn of(samples: &[Sample], how: &RecipeMatchingOwned) -> Self {
        let mut matched = Self { of_band: vec![BTreeMap::new(); samples.len()], ..Self::default() };
        let placed = matched.placed(samples);
        matched.tolerance = how.tolerance.unwrap_or_else(|| half_width(&placed, &matched.across));
        let mut kinds: Vec<Vec<Placed<'_>>> = Vec::new();
        for one in placed {
            match kinds.iter_mut().find(|kind| kind.first().is_some_and(|first| is_of_same(first.found, one.found))) {
                Some(kind) => kind.push(one),
                None => kinds.push(vec![one]),
            }
        }
        let has_several = kinds.len() > 1;
        let mut names = Vec::new();
        let mut parts = Vec::new();
        for kind in &kinds {
            let of = if has_several {
                kind.first().map(|one| one.found.band.says_of.as_str())
            } else {
                None
            };
            for mut part in matched.parts(kind, how) {
                if let Some(of) = of {
                    part.name = format!("{} of {of}", part.name);
                }
                parts.push(part);
            }
        }
        add_lacking(&mut parts, how);
        for part in parts {
            if matched.groups.len() == BANDS_MAX {
                matched.left_out = matched.left_out.saturating_add(Count::new(1));
                continue;
            }
            let part = Part { name: unused(&part.name, &names), ..part };
            names.push(part.name.clone());
            matched.add(samples.len(), part);
        }
        matched
    }

    /// The group that the band `at` of the table `table` is in.
    pub(crate) fn group_of(&self, table: usize, at: BandAt) -> Option<usize> {
        self.of_band.get(table)?.get(&at)?.group
    }

    /// Whether the bands of `step` come in the same order in the tables `a` and `b`, so that a number of a band means the same
    /// one in both.
    pub(crate) fn has_same_order(&self, step: Index<Item, u16>, (a, b): (usize, usize)) -> bool {
        let (Some(a), Some(b)) = (self.of_band.get(a), self.of_band.get(b)) else {
            return true;
        };
        let is_same = |a: &Went, b: &Went| match (a.group, b.group) {
            (None, None) => (a.place - b.place).abs() <= self.tolerance,
            (a, b) => a == b,
        };
        let mut own = a.iter().filter(|(at, _)| at.step == step);
        own.all(|(at, went)| b.get(at).is_none_or(|other| is_same(went, other)))
    }

    /// Every band of `samples` whose place can be told in the unit of the first one's.
    fn placed<'a>(&mut self, samples: &'a [Sample]) -> Vec<Placed<'a>> {
        let mut all = samples.iter().flat_map(|sample| &sample.bands);
        self.across = all.next().map(|found| found.units.across.clone()).unwrap_or_default();
        let mut placed = Vec::new();
        for (table, sample) in samples.iter().enumerate() {
            let mut other = BTreeSet::new();
            for found in &sample.bands {
                let factor = found.units.across.factor_to(&self.across);
                match factor.map(|factor| found.band.place.value * factor).filter(|place| place.is_finite()) {
                    Some(place) => {
                        self.of_band[table].insert(found.at, Went { group: None, place });
                        placed.push(Placed { table, found, place });
                    }
                    None => {
                        other.insert(found.units.across.symbol().to_owned());
                    }
                }
            }
            for unit in other {
                let note = format!("Bands with places in \"{unit}\" are left out: those before are in \"{}\".", self.across.symbol());
                self.notes.push((table, note));
            }
        }
        placed
    }

    /// The bands `kind`, all of the same columns, by the band they are.
    fn parts<'a>(&mut self, kind: &[Placed<'a>], how: &RecipeMatchingOwned) -> Vec<Part<'a>> {
        if how.bands.is_empty() {
            return self.at_same_places(kind);
        }
        let mut parts = Vec::new();
        add_lacking(&mut parts, how);
        for one in kind {
            let off = |place: f64| (one.place - place).abs();
            let near = parts.iter_mut().min_by(|a, b| off(a.place).total_cmp(&off(b.place)));
            match near.filter(|near| off(near.place) <= self.tolerance) {
                Some(near) => near.members.push(*one),
                None => self.not_asked = self.not_asked.saturating_add(Count::new(1)),
            }
        }
        parts.retain(|part| !part.members.is_empty());
        parts
    }

    /// The bands `kind` by place: those of one group are no farther apart than the tolerance, and no two are of one step of one
    /// table.
    fn at_same_places<'a>(&self, kind: &[Placed<'a>]) -> Vec<Part<'a>> {
        let mut sorted = kind.to_vec();
        sorted.sort_by(|a, b| a.place.total_cmp(&b.place));
        let mut groups: Vec<Vec<Placed<'a>>> = Vec::new();
        for one in sorted {
            let fits = |group: &&mut Vec<Placed<'a>>| {
                let is_near = group.first().is_some_and(|first| one.place - first.place <= self.tolerance);
                is_near && group.iter().all(|other| (other.table, other.found.at.step) != (one.table, one.found.at.step))
            };
            match groups.last_mut().filter(fits) {
                Some(group) => group.push(one),
                None => groups.push(vec![one]),
            }
        }
        let named = groups.into_iter().map(|members| {
            let place = members.iter().map(|one| one.place).sum::<f64>() / members.len() as f64;
            Part { name: format!("Band at {}", self.told(place)), place, members }
        });
        named.collect()
    }

    /// `place` with as many digits as the tolerance tells apart, and its unit.
    pub(crate) fn told(&self, place: f64) -> String {
        let mut decimals = 0;
        let mut step = self.tolerance;
        while decimals < DECIMALS_MAX && step < 1.0 {
            step *= 10.0;
            decimals += 1;
        }
        let text = format!("{place:.decimals$}");
        let text = if decimals > 0 {
            text.trim_end_matches('0').trim_end_matches('.')
        } else {
            &text
        };
        // a place just below 0 is 0
        let text = if text == "-0" { "0" } else { text };
        [text, self.across.symbol()].join(" ").trim_end().to_owned()
    }

    /// Notes that the band `band` of the table `table` is in the group at `at`.
    fn went(&mut self, table: usize, band: BandAt, at: usize) {
        if let Some(went) = self.of_band.get_mut(table).and_then(|of| of.get_mut(&band)) {
            went.group = Some(at);
        }
    }

    /// Adds the group of `members`. Its numbers all come from one step, the last that found it: of a search and a fit after it
    /// the fit counts, also in a table where it found none.
    fn add(&mut self, tables: usize, part: Part<'_>) {
        let Part { name, place, members } = part;
        let last = members.iter().map(|one| one.found.at.step).max();
        let mut bands: Vec<Option<(f64, BandFound)>> = vec![None; tables];
        let at = self.groups.len();
        for one in &members {
            // what is said of a band that an earlier step found is about this one too
            if Some(one.found.at.step) != last {
                self.went(one.table, one.found.at, at);
                continue;
            }
            let off = (one.place - place).abs();
            let Some(own) = bands.get_mut(one.table) else { continue };
            let is_nearer = own.as_ref().is_none_or(|(other, _)| off < *other);
            let farther = if is_nearer {
                own.replace((off, one.found.clone())).map(|(_, found)| found)
            } else {
                Some(one.found.clone())
            };
            if let Some(farther) = farther {
                let factor = farther.units.across.factor_to(&self.across).unwrap_or(1.0);
                let there = self.told(farther.band.place.value * factor);
                self.notes
                    .push((one.table, format!("A further band at {there} is within the tolerance of {name} and is left out.")));
            }
        }
        for (table, band) in bands.iter().enumerate() {
            if let Some((_, found)) = band {
                self.went(table, found.at, at);
            }
        }
        let first = members.iter().find(|one| Some(one.found.at.step) == last).map(|one| one.found);
        let of = |found: &BandFound| (found.band.says_across.as_str().to_owned(), found.band.says_of.as_str().to_owned());
        self.groups.push(Group {
            name,
            place,
            of: first.map(of).unwrap_or_default(),
            across: self.across.clone(),
            up: first.map(|found| found.units.up.clone()).unwrap_or_default(),
            bands: bands.into_iter().map(|band| band.map(|(_, found)| found)).collect(),
        });
    }
}

/// Adds the bands asked for that are not among `parts`: their columns stay empty, and so tell that they were looked for. All are
/// in the order they were asked for then.
fn add_lacking(parts: &mut Vec<Part<'_>>, how: &RecipeMatchingOwned) {
    for asked in how.bands.iter() {
        if parts.iter().all(|part| part.place.total_cmp(&asked.place).is_ne()) {
            parts.push(Part {
                name: asked.name.as_str().to_owned(),
                place: asked.place,
                members: Vec::new(),
            });
        }
    }
    let place_of = |part: &Part<'_>| how.bands.iter().position(|asked| asked.place.total_cmp(&part.place).is_eq());
    parts.sort_by_key(place_of);
}

/// Whether both are bands of the same column over the same one.
fn is_of_same(a: &BandFound, b: &BandFound) -> bool {
    a.band.says_across == b.band.says_across && a.band.says_of == b.band.says_of
}

/// Half of the median width of the bands `placed`, in the unit `across`; 0 where none has a width.
fn half_width(placed: &[Placed<'_>], across: &Unit) -> f64 {
    let width = |one: &Placed<'_>| Some(one.found.band.width.value * one.found.units.across.factor_to(across)?);
    let mut widths: Vec<f64> = placed.iter().filter_map(width).filter(|width| width.is_finite() && *width > 0.0).collect();
    widths.sort_by(f64::total_cmp);
    widths.get(widths.len() / 2).map_or(0.0, |middle| middle / 2.0)
}
