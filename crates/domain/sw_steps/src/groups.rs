//! Puts bursts that are alike into groups.

use crate::line::{Field, ROWS_MAX, made, refuse, refused};
use crate::words::{UNKNOWN, digits, doubtful, many, told};
use eventfull_step_module::api::{
    FindingsOwned, InputInfoOwned, NeedOwned, OutputOwned, PlanOwned, Relation, RequestOwned, RoleNeeded, Rows, StepInfoOwned,
};
use eventfull_step_module::tables::{CellsOwned, ColumnAt, ColumnOwned, KindOwned, NoteOwned, Place, Role, Stored};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, need, settings, share, unfit};
use exact_units::units::Item;
use exact_units::{Count, Range};
use shrink_wrap::prelude::*;
use sw_burst_maths::{Compared, Feature, Groups, GroupsAsked, Placed, SHAPE_PARTS, group};

/// The sizes bursts are compared by, in the order of the needs, by the names of the columns that the decay step makes.
const SIZES: [&str; 6] = ["Length", "Peak", "Energy", "Decay", "Frequency", "Spacing"];
/// The first column there is: a place to tell of all of them.
const FIRST: ColumnAt = ColumnAt { table: 0, column: 0 };

/// Settings of the groups.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq))]
pub struct GroupsSettings {
    /// What bursts are compared by.
    pub by: GroupsBy,
    /// Compares the length, where the sizes count. Each size counts by its ratio: twice as long is as far off as half.
    pub length: bool,
    /// Compares the peak.
    pub peak: bool,
    /// Compares the energy.
    pub energy: bool,
    /// Compares the decay time. A burst that does not decay is in no group then.
    pub decay: bool,
    /// Compares the ring frequency. A burst that does not ring is in no group then.
    pub frequency: bool,
    /// Compares the time since the burst before.
    pub spacing: bool,
    /// How many groups. Not set: as many as lie clearly apart.
    pub groups: Option<Count<Item, u8, Range<1, 32>>>,
    /// The fewest bursts that make a group. Not set: 3, or one in 50 where that is more.
    pub least: Option<Count<Item, u16, Range<2, 1000>>>,
    /// The greatest distance of a burst to its group, in units of the spread of that group, 1 to 100. One farther off is in none.
    pub reach: f64,
}

/// What bursts are compared by.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default), ww_repr = unib32)]
pub enum GroupsBy {
    /// The sizes that are turned on.
    #[default]
    Sizes,
    /// The shape: the height in eight equal parts of each burst, whatever its length and its peak.
    Shape,
    /// The shape and the sizes that are turned on. The shape counts as much as one size.
    Both,
}

impl Default for GroupsSettings {
    fn default() -> Self {
        Self {
            by: GroupsBy::Sizes,
            length: true,
            peak: true,
            energy: true,
            decay: false,
            frequency: false,
            spacing: false,
            groups: None,
            least: None,
            reach: GroupsAsked::default().reach,
        }
    }
}

type Own = GroupsSettings;

impl Group for GroupsSettings {
    const ID: &'static str = "tech.vhrd.scopewright-steps.groups";
    const LABEL: &'static str = "Groups";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::groups::GroupsSettings);

    fn check(&self) -> Result<(), Field> {
        if !(1.0..=100.0).contains(&self.reach) {
            return Err(("reach", "Give a distance from 1 to 100.".to_owned()));
        }
        match self.by {
            GroupsBy::Unknown(_) => Err(("by", UNKNOWN.to_owned())),
            GroupsBy::Sizes if !self.sizes().contains(&true) => Err(("by", "Turn on a size, or compare the shape.".to_owned())),
            GroupsBy::Sizes | GroupsBy::Shape | GroupsBy::Both => Ok(()),
        }
    }
}

impl GroupsSettings {
    /// Whether each of [SIZES] is turned on.
    const fn sizes(&self) -> [bool; SIZES.len()] {
        [self.length, self.peak, self.energy, self.decay, self.frequency, self.spacing]
    }

    /// Whether the need at `need` counts: a size, or a part of the shape after them.
    fn counts(&self, need: usize) -> bool {
        match self.sizes().get(need) {
            Some(is_on) => *is_on && self.by != GroupsBy::Shape,
            None => self.by != GroupsBy::Sizes,
        }
    }

    const fn asked(&self) -> GroupsAsked {
        GroupsAsked { groups: self.groups, least: self.least, reach: self.reach }
    }
}

/// The name of the need at `need`.
fn name_of(need: usize) -> String {
    match SIZES.get(need) {
        Some(size) => (*size).to_owned(),
        None => format!("Shape {}", need + 1 - SIZES.len()),
    }
}

/// The step.
pub(crate) struct GroupBursts;

impl Step for GroupBursts {
    fn info(&self) -> StepInfoOwned {
        let needs = (0..SIZES.len() + SHAPE_PARTS).map(|at| NeedOwned {
            // a table goes in with a column at least, and every burst has a length
            columns_min: u16::from(at == 0),
            ..need(&name_of(at), RoleNeeded::Any)
        });
        StepInfoOwned {
            id: "groups".into(),
            label: "Groups of bursts".into(),
            about: "Puts bursts that are alike into groups, by the columns of \"Decay of bursts\" or others of the same names. Each \
                    gets its group and its distance to it. It misleads where a size changes without a gap: the cut is then by chance."
                .into(),
            menu: "Bursts".into(),
            settings: vec![Own::ID.into()],
            inputs: vec![InputInfoOwned {
                label: "Bursts".into(),
                tables_min: 1,
                tables_max: 1,
                needs: needs.collect(),
            }],
            drawn: vec![],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let own: Own = settings(&request.settings)?;
        own.check().map_err(refuse::<Own>)?;
        compared(request, &own)?;
        let column = |name: &str| ColumnOwned {
            name: name.to_owned(),
            unit: String::new(),
            role: Role::Measured,
            kind: KindOwned::Number { stored: Stored::F64 },
        };
        let table = OutputOwned {
            name: "Groups".into(),
            rows: Rows::Of { table: 0 },
            columns: ["Group", "Distance"].map(|name| made(column(name), Relation::New)).into(),
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let own: Own = settings(&request.settings)?;
            let (places, lacking) = compared(&request, &own)?;
            let columns = desk.numbers(ROWS_MAX).await?.into_iter().next().unwrap_or_default();
            desk.rest(Some(share(0.1))).await;
            let features: Vec<Feature> = columns
                .into_iter()
                .enumerate()
                .filter_map(|(at, values)| {
                    let (_, compared) = places.iter().find(|(place, _)| *place == at)?;
                    Some(Feature { compared: *compared, values })
                })
                .collect();
            let groups = group(&features, &own.asked()).map_err(|error| refused(FIRST, error))?;
            let number = |placed: fn(&Placed) -> f64| -> CellsOwned {
                CellsOwned::numbers(groups.placed.iter().map(|own| own.as_ref().map_or(f64::NAN, placed)).collect())
            };
            let cells = vec![number(|placed| f64::from(placed.group.get())), number(|placed| placed.distance)];
            desk.give(0, cells).await;
            let mut notes = notes(&groups, &own);
            if !lacking.is_empty() {
                let lacking = lacking.join(", ");
                notes.push(doubtful(format!("Not compared, as the table has no column of that name: {lacking}.")));
            }
            Ok(FindingsOwned { notes, ..FindingsOwned::default() })
        })
    }
}

/// The columns that count, by their place in the request, and the names of those that are not there.
fn compared(request: &RequestOwned, own: &Own) -> StepResult<(Vec<(usize, Compared)>, Vec<String>)> {
    let there = request.tables.first().map(|table| table.columns.as_slice()).unwrap_or_default();
    let mut places = Vec::new();
    let mut lacking = Vec::new();
    for need in (0..SIZES.len() + SHAPE_PARTS).filter(|need| own.counts(*need)) {
        let compared = if need < SIZES.len() { Compared::Size } else { Compared::Part };
        match there.iter().position(|column| usize::from(column.need) == need) {
            Some(at) => places.push((at, compared)),
            None => lacking.push(name_of(need)),
        }
    }
    if places.is_empty() {
        let why = format!("The table has no column to compare by. It needs one of these: {}.", lacking.join(", "));
        return Err(unfit(Place::All, why));
    }
    Ok((places, lacking))
}

fn notes(groups: &Groups, own: &Own) -> Vec<NoteOwned> {
    let all = groups.placed.len();
    let sizes: Vec<String> = groups.sizes.iter().map(|size| size.get().to_string()).collect();
    let mut notes = Vec::new();
    if sizes.is_empty() {
        let why = match all {
            0 => "the table has no burst".to_owned(),
            1 => "a single burst has none to compare it with".to_owned(),
            _ => format!("{all} bursts are too few or too different"),
        };
        notes.push(told(format!("No group: {why}.")));
    } else {
        notes.push(told(format!("{} of {} bursts.", many(sizes.len(), "group"), sizes.join(", "))));
    }
    if let Some(wanted) = own.groups.filter(|wanted| usize::from(wanted.get()) > sizes.len()) {
        notes.push(doubtful(format!("{} groups were asked for, and the bursts make {}.", wanted.get(), sizes.len())));
    }
    let lacking = groups.lacking.get();
    let none = groups.placed.iter().filter(|placed| placed.is_none()).count().saturating_sub(lacking as usize);
    if none > 0 && !sizes.is_empty() {
        notes.push(told(format!(
            "{} farther than {} from each group, in none.",
            many(none, "burst"),
            digits(own.reach)
        )));
    }
    if lacking > 0 {
        notes.push(doubtful(format!("{} without a value to compare, in no group.", many(lacking as usize, "burst"))));
    }
    notes
}
