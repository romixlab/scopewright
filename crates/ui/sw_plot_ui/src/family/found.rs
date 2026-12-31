//! Which tables go together, and what each is called.

use crate::open::OpenTable;
use eventfull_dataset::Columns;
use eventfull_dataset_view::{Candidate, Family};
use std::collections::BTreeSet;
use sw_api::sw_api_types::{DataPlaceOwned, DataRefOwned};
use sw_panels::shown_name;
use ww_si::Count;
use ww_si::units::Item;

/// Most tables of a family that are drawn; the others are named under a fold.
pub(super) const MEMBERS_MAX: usize = 32;
/// Most tables that one family is made of; those after them are only counted.
pub(super) const CANDIDATES_MAX: usize = 256;
/// Most conditions of different names in all tables of a family: each is looked for in every table, and a legend may
/// name each. A table that has more alone is in no family.
const CONDITIONS_MAX: usize = 64;
/// Most conditions of all tables of a family, counted in each: every one is held against the others in a frame.
const CONDITIONS_TOGETHER_MAX: usize = 4096;
/// Most conditions that a title names; it counts the others.
const NAMED_MAX: usize = 3;

/// A table of a family.
pub(super) struct Kin {
    pub(super) table: OpenTable,
    /// What sets it apart, bounded and fit to show: `85 °C`. No other of the family has the same.
    pub(super) legend: String,
}

/// The family of a table.
pub(super) struct Found {
    /// The conditions that differ, in words: `temperature and supply`; `name` where none does.
    pub(super) by: String,
    /// What a person should know before they compare: more than one condition differs, or none.
    pub(super) remark: Option<String>,
    /// The tables to draw, by the value of the first condition that differs.
    pub(super) members: Vec<Kin>,
    /// Which of the members it was looked for.
    pub(super) own: usize,
    /// The legends of those beyond [MEMBERS_MAX].
    pub(super) rest: Vec<String>,
    /// How many tables with the same columns were not looked at, being beyond [CANDIDATES_MAX] or
    /// with more conditions than there is room for.
    pub(super) unseen: Count<Item, u64>,
}

/// The family that `table` is in among `others`; `None` when it is in none.
pub(super) fn find(table: OpenTable, others: &[OpenTable]) -> Option<Found> {
    let (tables, unseen) = candidates(table, others)?;
    let names: Vec<String> = tables.iter().map(OpenTable::name).collect();
    let listed: Vec<Candidate<'_>> = names
        .iter()
        .zip(&tables)
        .map(|(name, table)| Candidate {
            name,
            columns: table.source.columns(),
            conditions: table.source.conditions(),
        })
        .collect();
    // no table is in two, so there is at most one
    let is_own = |family: &Family| family.members.iter().any(|member| member.candidate == 0);
    let family = Family::of(&listed).into_iter().find(is_own)?;
    let mut own = family.members.iter().position(|member| member.candidate == 0)?;
    let mut members = kin(&family, &tables);
    if own >= MEMBERS_MAX {
        // the table the family was opened for is always drawn: it takes the last place
        if let Some(part) = members.get_mut(MEMBERS_MAX - 1..=own) {
            part.rotate_right(1);
        }
        own = MEMBERS_MAX - 1;
    }
    let rest = members.split_off(MEMBERS_MAX.min(members.len()));
    let by = words(&family.by);
    let remark = match family.by.as_slice() {
        [] => Some("No condition sets these tables apart, so they go by their names.".to_owned()),
        [_] => None,
        _ => Some(format!("These tables differ in more than one condition: {by}.")),
    };
    Some(Found {
        by,
        remark,
        members,
        own,
        rest: rest.into_iter().map(|kin| kin.legend).collect(),
        unseen,
    })
}

/// `table` and those of `others` that may be of its family, each once, and how many there was no room for. `None` where
/// `table` itself can't be held against others.
fn candidates(table: OpenTable, others: &[OpenTable]) -> Option<(Vec<OpenTable>, Count<Item, u64>)> {
    if !is_comparable(&table) {
        return None;
    }
    let columns = table.source.columns().clone();
    let mut together = table.source.conditions().iter().len();
    let mut names: BTreeSet<String> = table.source.conditions().iter().map(|condition| condition.name.clone()).collect();
    let mut tables = vec![table];
    let mut unseen = 0;
    for other in others {
        let may_join = has_names_of(&columns, other.source.columns()) && is_comparable(other);
        if !may_join || tables.iter().any(|held| held.at == other.at) {
            continue;
        }
        let conditions = other.source.conditions();
        let of_its_own = conditions.iter().filter(|condition| !names.contains(&condition.name));
        let new: Vec<String> = of_its_own.map(|condition| condition.name.clone()).collect();
        let with_it = together + conditions.iter().len();
        let has_room = names.len() + new.len() <= CONDITIONS_MAX && with_it <= CONDITIONS_TOGETHER_MAX;
        if tables.len() < CANDIDATES_MAX && has_room {
            together = with_it;
            names.extend(new);
            tables.push(other.clone());
        } else {
            unseen += 1;
        }
    }
    Some((tables, Count::new(unseen)))
}

fn is_comparable(table: &OpenTable) -> bool {
    table.source.conditions().iter().len() <= CONDITIONS_MAX
}

/// Whether the columns of two tables have the same names in the same order. [Family::of] judges kinds and units.
fn has_names_of(a: &Columns, b: &Columns) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.name == b.name)
}

/// The members of `family` in its order. Where two would be called the same, it follows where they lie, and a number
/// where that is the same as far as it is shown.
fn kin(family: &Family, tables: &[OpenTable]) -> Vec<Kin> {
    let legends: Vec<String> = family.members.iter().map(|member| shown_name(&member.legend)).collect();
    let mut members = Vec::with_capacity(legends.len());
    let mut taken = BTreeSet::new();
    for (member, legend) in family.members.iter().zip(&legends) {
        let Some(table) = tables.get(member.candidate) else {
            continue;
        };
        let is_twice = legends.iter().filter(|other| *other == legend).count() > 1;
        let legend = if is_twice {
            format!("{legend} ({})", lies_at(&table.at))
        } else {
            legend.clone()
        };
        let legend = untaken(legend, &taken);
        taken.insert(legend.clone());
        members.push(Kin { table: table.clone(), legend });
    }
    members
}

/// Where a table lies: `data/efficiency`, `data/efficiency in lab` for one of an attached place.
fn lies_at(at: &DataRefOwned) -> String {
    let path = shown_name(&at.path.0);
    match &at.place {
        DataPlaceOwned::Project => path,
        DataPlaceOwned::Pc => format!("{path} on this PC"),
        DataPlaceOwned::Attached(name) => format!("{path} in {}", shown_name(name)),
        DataPlaceOwned::Unknown(_) => format!("{path} in a place of a later version"),
    }
}

/// `legend`, or with the first number from 2 on that none of `taken` has: `25 °C #2`.
fn untaken(legend: String, taken: &BTreeSet<String>) -> String {
    if !taken.contains(&legend) {
        return legend;
    }
    // of one number more than there are legends, one is free
    let mut numbered = (2..=taken.len() + 2).map(|number| format!("{legend} #{number}"));
    numbered.find(|name| !taken.contains(name)).unwrap_or(legend)
}

/// The conditions `by` in words: `temperature`, `temperature and supply`; `name` for none.
fn words(by: &[String]) -> String {
    let (named, others) = by.split_at(by.len().min(NAMED_MAX));
    let mut parts: Vec<String> = named.iter().map(|name| shown_name(name)).collect();
    match others.len() {
        0 => {}
        1 => parts.push("1 other condition".to_owned()),
        count => parts.push(format!("{count} other conditions")),
    }
    match parts.as_slice() {
        [] => "name".to_owned(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}
