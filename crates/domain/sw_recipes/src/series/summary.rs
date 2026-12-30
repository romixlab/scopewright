//! The table with a row for each table that a recipe ran on.

use super::columns::Gathered;
use super::matched::{Group, Matched};
use super::ratios::{ONE_FIT, Of, Pair, inverse, named, says_as_much, times, with_names};
use super::sample::{About, BandFound, FigureFound, Sample};
use eventfull_dataset::{Column, ColumnKind, Condition, ConditionValue, Conditions, DatasetError, HeldTable, NAME_BYTES_MAX, Role, Unit};
use std::collections::BTreeSet;
use sw_data_api::RecipeMatchingOwned;
use sw_items::recipe::RecipeMeasure;
use ww_si::units::Item;
use ww_si::{Index, Ppm};

/// The column with the name of each table.
pub(crate) const TABLE: &str = "Table";
/// The column with what failed or is in doubt.
pub(crate) const NOTES: &str = "Notes";
/// The condition with the tolerance that bands were matched by.
pub(crate) const TOLERANCE: &str = "Band tolerance";
/// The condition with the band that ratios are to.
pub(crate) const RATIOS_TO: &str = "Ratios to";
/// What is told where marks are counted.
const SINGLE_MARKS: &str = "What a step marked is counted in each row. Each mark with its numbers stands in the result of its table; \
                            where the results are not kept, run the recipe on that table alone to see them.";
/// Most conditions that get a column.
const CONDITIONS_MAX: usize = 64;
/// Most figures that get a column, and most limits.
const FIGURES_MAX: usize = 128;
/// Most bytes of the notes of a row.
const ROW_NOTES_BYTES_MAX: usize = 4_000;

/// The number of percent that `confidence` is.
fn chance_of(confidence: Ppm<u32>) -> f64 {
    f64::from(confidence.get()) / 10_000.0
}

/// The summary, not kept yet.
#[derive(Debug)]
pub(crate) struct Summary {
    pub(crate) table: HeldTable,
    /// What is to know of all of it, a sentence each.
    pub(crate) told: Vec<String>,
    /// Which rows have notes.
    pub(crate) has_notes: Vec<bool>,
}

/// The summary under way.
struct Making<'a> {
    samples: &'a [Sample],
    matched: Matched,
    /// Whether the bands have names that were asked for, and not only their places.
    has_names: bool,
    gathered: Gathered,
    /// Which groups have columns with their ratios, and over which group each.
    over: Vec<(usize, usize)>,
    told: Vec<String>,
    /// The notes of each row beside those of its table.
    notes: Vec<Vec<String>>,
}

/// The summary of `samples`, a row for each, its bands matched as `how` says.
///
/// # Errors
///
/// The columns make no table.
pub(crate) fn summary(samples: &[Sample], how: &RecipeMatchingOwned) -> Result<Summary, DatasetError> {
    let mut matched = Matched::of(samples, how);
    let mut notes = vec![Vec::new(); samples.len()];
    for (table, note) in core::mem::take(&mut matched.notes) {
        notes[table].push(note);
    }
    let mut making = Making {
        samples,
        matched,
        has_names: !how.bands.is_empty(),
        gathered: Gathered::keeping(&[TABLE, NOTES]),
        over: Vec::new(),
        told: Vec::new(),
        notes,
    };
    making.gathered.add_kept(Column::label(TABLE), labels(samples).into_iter().map(Some).collect());
    let mut shared = making.conditions();
    making.bands();
    let over = making.ratios(how);
    making.figures();
    making.limits();
    making.marks();
    if !making.matched.groups.is_empty() {
        let across = making.matched.across.symbol();
        shared.push(Condition::number(&free(TOLERANCE, &shared), making.matched.tolerance, across));
    }
    if let Some(over) = over {
        shared.push(Condition::text(&free(RATIOS_TO, &shared), &over));
    }
    let rows: Vec<Option<String>> = (0..samples.len()).map(|row| making.notes_of(row)).collect();
    let has_notes = rows.iter().map(Option::is_some).collect();
    // near the front: they say which rows to doubt
    making.gathered.put_second(Column::new(NOTES, ColumnKind::Text), rows);
    making.tell_matching(how);
    let table = making.gathered.table(Conditions::new(shared)?)?;
    Ok(Summary { table, told: making.told, has_notes })
}

/// `name`, or another like it that none of `conditions` has.
fn free(name: &str, conditions: &[Condition]) -> String {
    let used: Vec<String> = conditions.iter().map(|condition| condition.name.clone()).collect();
    crate::hand::unused(name, &used)
}

/// What each row is called: the name of its table, or its whole path where two have one name.
fn labels(samples: &[Sample]) -> Vec<String> {
    let name = |sample: &Sample| sample.table.rsplit('/').next().unwrap_or(&sample.table).to_owned();
    let names: BTreeSet<String> = samples.iter().map(name).collect();
    if names.len() == samples.len() {
        samples.iter().map(name).collect()
    } else {
        samples.iter().map(|sample| sample.table.clone()).collect()
    }
}

/// The one of `groups` nearest to `place` that is of the same kind as `group` and at most `tolerance` off, with where it is.
fn nearest<'a>(groups: &'a [Group], group: &Group, (place, tolerance): (f64, f64)) -> Option<(usize, &'a Group)> {
    let off = |group: &Group| (group.place - place).abs();
    let same = groups.iter().enumerate();
    let same = same.filter(|(_, other)| other.of == group.of && off(other) <= tolerance);
    same.min_by(|(_, a), (_, b)| off(a).total_cmp(&off(b)))
}

/// Whether `name` tells a band by its number: `Height of band 2 over band 1`.
fn names_a_band(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.split("band ").skip(1).any(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// The unit of the areas of bands with the heights `up` and the places `across`.
fn area_unit(up: &Unit, across: &Unit) -> Unit {
    let both: Vec<&str> = [up.symbol(), across.symbol()].into_iter().filter(|unit| !unit.is_empty()).collect();
    let unit = both.join("·");
    // no column has a longer one
    if unit.len() > NAME_BYTES_MAX {
        Unit::none()
    } else {
        Unit::from(unit.as_str())
    }
}

/// Numbers that belong in one column.
struct Numbers {
    step: Index<Item, u16>,
    about: Told,
    name: String,
    unit: Unit,
    cells: Vec<Option<RecipeMeasure>>,
    /// Whether one of them says what no other column does.
    says_more: bool,
}

/// What the numbers of a column are about.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Told {
    All,
    Column(String),
    Group(usize),
}

/// A number on its way into a column.
struct Coming {
    table: usize,
    step: Index<Item, u16>,
    about: Told,
    name: String,
    unit: Unit,
    number: RecipeMeasure,
    /// Whether no other column says it.
    says_more: bool,
}

impl Making<'_> {
    /// Adds a column for each condition that differs between the tables; the others hold for all of the summary.
    fn conditions(&mut self) -> Vec<Condition> {
        let samples = self.samples;
        let known: Vec<&Conditions> = samples.iter().filter_map(|sample| sample.conditions.as_ref()).collect();
        let mut names: Vec<&str> = Vec::new();
        for condition in known.iter().flat_map(|conditions| conditions.iter()) {
            if !names.contains(&condition.name.as_str()) {
                names.push(&condition.name);
            }
        }
        let (mut shared, mut count) = (Vec::new(), 0_usize);
        for name in names {
            let first = known.iter().find_map(|conditions| conditions.get(name));
            let Some(first) = first else { continue };
            if known.iter().all(|conditions| conditions.get(name).is_some_and(|value| value.same(first))) {
                shared.push(Condition { name: name.to_owned(), value: first.clone() });
                continue;
            }
            count += 1;
            if count <= CONDITIONS_MAX {
                let of = |sample: &Sample| sample.conditions.as_ref().and_then(|conditions| conditions.get(name).cloned());
                let cells = samples.iter().map(of).collect();
                self.condition(name, first, cells);
            }
        }
        if count > CONDITIONS_MAX {
            let more = count - CONDITIONS_MAX;
            self.told.push(format!("{more} more conditions differ: at most {CONDITIONS_MAX} have a column."));
        }
        shared
    }

    /// Adds a column for the condition `name`: numbers where all go together with the unit of the `first`.
    fn condition(&mut self, name: &str, first: &ConditionValue, cells: Vec<Option<ConditionValue>>) {
        if let ConditionValue::Number { unit, .. } = first {
            let number = |cell: &ConditionValue| match cell {
                ConditionValue::Number { value, unit: own } => Some(value * own.factor_to(unit)?),
                ConditionValue::Text(_) => None,
            };
            let numbers: Vec<Option<f64>> = cells.iter().map(|cell| cell.as_ref().and_then(number)).collect();
            if numbers.iter().zip(&cells).all(|(number, cell)| number.is_some() == cell.is_some()) {
                self.gathered.add_numbers(name, unit, Role::Independent, &numbers);
                return;
            }
        }
        self.gathered
            .add_texts(name, cells.into_iter().map(|cell| cell.map(|cell| cell.to_string())).collect());
    }

    /// Adds the place, the width, the height and the area of each band.
    fn bands(&mut self) {
        for group in &self.matched.groups {
            let cells = |factor: &dyn Fn(&BandFound) -> Option<f64>, number: fn(&BandFound) -> RecipeMeasure| {
                let of = |band: &Option<BandFound>| {
                    let band = band.as_ref()?;
                    Some(times(number(band), factor(band)?))
                };
                group.bands.iter().map(of).collect::<Vec<_>>()
            };
            let across = |band: &BandFound| band.units.across.factor_to(&group.across);
            let up = |band: &BandFound| band.units.up.factor_to(&group.up);
            let both = |band: &BandFound| Some(across(band)? * up(band)?);
            let area = area_unit(&group.up, &group.across);
            let numbers = [
                ("place", &group.across, cells(&across, |found| found.band.place)),
                ("width", &group.across, cells(&across, |found| found.band.width)),
                ("height", &group.up, cells(&up, |found| found.band.height)),
                ("area", &area, cells(&both, |found| found.band.area)),
            ];
            for (what, unit, numbers) in numbers {
                self.gathered.add_measures(&format!("{}, {what}", group.name), unit, &numbers);
            }
            for (row, band) in group.bands.iter().enumerate() {
                if let Some(band) = band.as_ref().filter(|band| up(band).is_none()) {
                    let (own, other) = (band.units.up.symbol(), group.up.symbol());
                    let note = format!("The height of {} is in \"{own}\" and not in \"{other}\", so it is left out.", group.name);
                    self.notes[row].push(note);
                }
            }
        }
    }

    /// Adds the heights and the areas of the bands over those of the band that `how` names; what that band is called.
    fn ratios(&mut self, how: &RecipeMatchingOwned) -> Option<String> {
        let place = how.ratios_to?;
        let groups = &self.matched.groups;
        let (mut over, mut has_independent) = (None, false);
        // each reason once in a row, however many of its ratios it is of
        let mut reasons: Vec<BTreeSet<&'static str>> = vec![BTreeSet::new(); self.samples.len()];
        for (top, group) in groups.iter().enumerate() {
            let Some((bottom, to)) = nearest(groups, group, (place, self.matched.tolerance)) else {
                continue;
            };
            over.get_or_insert_with(|| to.name.clone());
            if to.name == group.name {
                continue;
            }
            let bands = group.bands.iter().zip(&to.bands).zip(self.samples);
            let pairs: Vec<Option<Pair<'_>>> = bands.map(|((a, b), sample)| Some(Pair::of(sample, a.as_ref()?, b.as_ref()?))).collect();
            has_independent |= pairs.iter().flatten().any(Pair::is_of_two_steps);
            for (pair, reasons) in pairs.iter().zip(&mut reasons) {
                reasons.extend(pair.iter().flat_map(Pair::why_no_error));
            }
            let ratios = |of: Of| pairs.iter().map(|pair| pair.as_ref()?.ratio(of)).collect::<Vec<_>>();
            let name = format!("{} over {}", group.name, to.name);
            self.gathered.add_measures(&format!("{name}, height"), &Unit::none(), &ratios(Of::Heights));
            self.gathered.add_measures(&format!("{name}, area"), &Unit::none(), &ratios(Of::Areas));
            self.over.push((top, bottom));
        }
        let has_unknown = reasons.iter().any(|reasons| reasons.contains(&ONE_FIT));
        for (notes, reasons) in self.notes.iter_mut().zip(reasons) {
            notes.extend(reasons.into_iter().map(str::to_owned));
        }
        if over.is_none() {
            self.told.push(format!("No band lies at {} to take ratios to.", self.matched.told(place)));
        }
        self.tell_ratios(has_unknown, has_independent);
        over
    }

    /// Tells what the errors of the ratios are: `has_unknown` where one lacks because nobody said how those of its bands go
    /// together, `has_independent` where two steps found the bands.
    fn tell_ratios(&mut self, has_unknown: bool, has_independent: bool) {
        if has_unknown {
            self.told.push(ONE_FIT.to_owned());
        }
        if has_independent {
            self.told
                .push("The errors of ratios of bands of different steps take the two as independent of each other.".to_owned());
        }
    }

    /// Adds a column for each figure that a step found.
    fn figures(&mut self) {
        let samples = self.samples;
        let mut coming = Vec::new();
        for (table, sample) in samples.iter().enumerate() {
            let mut other = BTreeSet::new();
            for figure in &sample.figures {
                if names_a_band(&figure.name) && !self.is_in_order(figure.step, table) {
                    other.insert(figure.step);
                    continue;
                }
                let Some(about) = self.about(table, &figure.about) else { continue };
                coming.push(Coming {
                    table,
                    step: figure.step,
                    about,
                    name: self.figure_name(table, figure),
                    unit: figure.unit.clone(),
                    number: figure.number,
                    says_more: !self.is_there_as_ratio(table, figure),
                });
            }
            for step in other {
                self.notes[table].push(format!(
                    "Numbers of step {} that name a band by its number are left out: its bands come in another order than in the \
                     tables before.",
                    u32::from(step.get()) + 1
                ));
            }
        }
        self.figure_columns(coming);
    }

    /// Adds a column for each figure among `coming`, but for ratios of bands that have a column of their own already.
    fn figure_columns(&mut self, coming: Vec<Coming>) {
        for numbers in self.sorted(coming, "figures").into_iter().filter(|numbers| numbers.says_more) {
            let name = self.name_of(&numbers);
            if numbers.cells.iter().flatten().any(|number| number.error.is_some()) {
                self.gathered.add_measures(&name, &numbers.unit, &numbers.cells);
            } else {
                let cells: Vec<_> = numbers.cells.iter().map(|cell| cell.map(|cell| cell.value)).collect();
                self.gathered.add_numbers(&name, &numbers.unit, Role::Measured, &cells);
            }
        }
    }

    /// Whether a column of [ratios](Self::ratios) says all that `figure` of the table `table` does: the ratio of the same two bands,
    /// this way round or the other, with the same error where the figure has one.
    fn is_there_as_ratio(&self, table: usize, figure: &FigureFound) -> bool {
        let Some((of, a, b)) = named(&figure.name).filter(|_| figure.about == About::All) else {
            return false;
        };
        let bands = self.band_called(table, figure.step, a).zip(self.band_called(table, figure.step, b));
        bands.is_some_and(|(a, b)| {
            let own = self.own_ratio(table, of, (a, b));
            let own = own.or_else(|| self.own_ratio(table, of, (b, a)).and_then(inverse));
            own.is_some_and(|own| says_as_much(own, figure.number))
        })
    }

    /// The band that `step` calls `name` in the table `table`; `None` where it calls none so, or several.
    fn band_called(&self, table: usize, step: Index<Item, u16>, name: &str) -> Option<&BandFound> {
        let its = self.samples.get(table)?.bands.iter().filter(|found| found.at.step == step);
        let mut called = its.filter(|found| found.band.says_name.as_str().eq_ignore_ascii_case(name));
        called.next().filter(|_| called.next().is_none())
    }

    /// The ratio of `a` over `b` of the table `table`, where the summary has a column with it.
    fn own_ratio(&self, table: usize, of: Of, (a, b): (&BandFound, &BandFound)) -> Option<RecipeMeasure> {
        // the group may have the band of a later step
        let is_in =
            |group: usize, found: &BandFound| self.matched.groups[group].bands[table].as_ref().is_some_and(|own| own.at == found.at);
        let is_there = self.over.iter().any(|(top, bottom)| is_in(*top, a) && is_in(*bottom, b));
        is_there.then(|| Pair::of(&self.samples[table], a, b).ratio(of)).flatten()
    }

    /// The name of `figure` of the table `table`, with the names that were asked for in place of the numbers of bands.
    fn figure_name(&self, table: usize, figure: &FigureFound) -> String {
        if !self.has_names {
            return figure.name.clone();
        }
        with_names(&figure.name, |band| {
            let at = self.band_called(table, figure.step, band)?.at;
            let group = self.matched.group_of(table, at)?;
            // two bands of an earlier step can be in one group: its name would not tell them apart
            let mut others = self.samples[table]
                .bands
                .iter()
                .map(|found| found.at)
                .filter(|other| other.step == at.step && *other != at);
            let is_alone = others.all(|other| self.matched.group_of(table, other) != Some(group));
            is_alone.then(|| self.matched.groups[group].name.clone())
        })
    }

    /// Adds a column for each limit: the most a number can be is no value of it.
    fn limits(&mut self) {
        let mut coming = Vec::new();
        let samples = self.samples;
        for (table, sample) in samples.iter().enumerate() {
            for limit in &sample.limits {
                let Some(about) = self.about(table, &limit.about) else { continue };
                coming.push(Coming {
                    table,
                    step: limit.step,
                    about,
                    name: format!("{}, at most ({} %)", limit.name, chance_of(limit.confidence)),
                    unit: limit.unit.clone(),
                    number: RecipeMeasure { value: limit.at_most, error: None },
                    says_more: true,
                });
            }
        }
        for numbers in self.sorted(coming, "limits") {
            let cells: Vec<_> = numbers.cells.iter().map(|cell| cell.map(|cell| cell.value)).collect();
            self.gathered.add_numbers(&self.name_of(&numbers), &numbers.unit, Role::Measured, &cells);
        }
    }

    /// Adds how many marks each step made in each table; a step that made none in any table has no column.
    fn marks(&mut self) {
        let samples = self.samples;
        let all = || samples.iter().flat_map(|sample| &sample.marks);
        let steps: BTreeSet<_> = all().filter(|marks| marks.count.get() > 0).map(|marks| marks.step).collect();
        for step in steps.iter().copied() {
            let its = || all().filter(move |marks| marks.step == step);
            let kinds: BTreeSet<&str> = its().flat_map(|marks| &marks.kinds).map(String::as_str).collect();
            let label = its().next().map_or("", |marks| marks.label.as_str());
            // marks of several kinds go by the name of their step
            let kind = kinds.first().copied().filter(|kind| kinds.len() == 1 && !kind.is_empty());
            let what = kind.unwrap_or(label);
            let count = |sample: &Sample| {
                let found = sample.marks.iter().find(|marks| marks.step == step)?;
                Some(f64::from(found.count.get()))
            };
            let cells: Vec<Option<f64>> = samples.iter().map(count).collect();
            self.gathered.add_numbers(&format!("{what}, count"), &Unit::none(), Role::Measured, &cells);
        }
        if !steps.is_empty() {
            self.told.push(SINGLE_MARKS.to_owned());
        }
    }

    /// What a number of the table `table` is about; `None` where that is a band the summary does not have.
    fn about(&self, table: usize, about: &About) -> Option<Told> {
        Some(match about {
            About::All => Told::All,
            About::Column(name) => Told::Column(name.clone()),
            About::Band(at) => Told::Group(self.matched.group_of(table, *at)?),
        })
    }

    /// Whether the bands of `step` come in the table `table` as in the first one that has some.
    fn is_in_order(&self, step: Index<Item, u16>, table: usize) -> bool {
        let first = self.samples.iter().position(|sample| sample.bands.iter().any(|found| found.at.step == step));
        first.is_none_or(|first| self.matched.has_same_order(step, (first, table)))
    }

    /// The numbers `coming` by column, those of one name of one step together; `what` they are.
    fn sorted(&mut self, coming: Vec<Coming>, what: &str) -> Vec<Numbers> {
        let mut all: Vec<Numbers> = Vec::new();
        let mut left_out = 0_usize;
        for one in coming {
            let is_its = |numbers: &&mut Numbers| {
                let is_same = numbers.step == one.step && numbers.about == one.about && numbers.name == one.name;
                // a second one of that name in one table gets a column of its own
                is_same && numbers.cells[one.table].is_none()
            };
            if let Some(numbers) = all.iter_mut().find(is_its) {
                match one.unit.factor_to(&numbers.unit) {
                    Some(factor) => {
                        numbers.cells[one.table] = Some(times(one.number, factor));
                        numbers.says_more |= one.says_more;
                    }
                    None => {
                        let (own, other) = (one.unit.symbol(), numbers.unit.symbol());
                        self.notes[one.table].push(format!("{} is in \"{own}\" and not in \"{other}\", so it is left out.", one.name));
                    }
                }
            } else if all.len() < FIGURES_MAX {
                let mut cells = vec![None; self.samples.len()];
                cells[one.table] = Some(one.number);
                all.push(Numbers {
                    step: one.step,
                    about: one.about,
                    name: one.name,
                    unit: one.unit,
                    cells,
                    says_more: one.says_more,
                });
            } else {
                left_out += 1;
            }
        }
        if left_out > 0 {
            self.told.push(format!("{left_out} {what} have no column: there is room for {FIGURES_MAX}."));
        }
        all
    }

    fn name_of(&self, numbers: &Numbers) -> String {
        match &numbers.about {
            Told::All => numbers.name.clone(),
            Told::Column(column) => format!("{} of {column}", numbers.name),
            Told::Group(at) => format!("{}, {}", self.matched.groups[*at].name, numbers.name),
        }
    }

    /// All that is to be said of the row `row`; `None` where that is nothing.
    fn notes_of(&self, row: usize) -> Option<String> {
        let sample = &self.samples[row];
        let own = sample.notes.iter().map(|note| {
            let about = match &note.about {
                About::All => None,
                About::Column(name) => Some(name.clone()),
                About::Band(at) => Some(match self.matched.group_of(row, *at) {
                    Some(group) => self.matched.groups[group].name.clone(),
                    None => format!("band {}", u32::from(at.band.get()) + 1),
                }),
            };
            let by = [Some(note.by.clone()).filter(|by| !by.is_empty()), about];
            let by: Vec<String> = by.into_iter().flatten().collect();
            if by.is_empty() {
                note.text.clone()
            } else {
                format!("{}: {}", by.join(", "), note.text)
            }
        });
        let all: Vec<String> = own.chain(self.notes[row].iter().cloned()).collect();
        let mut text = String::new();
        for (at, note) in all.iter().enumerate() {
            if text.len() + note.len() + 2 > ROW_NOTES_BYTES_MAX {
                let more = all.len() - at;
                let more = format!("{more} more: run the recipe on this table alone to read them.");
                text.push_str(&more);
                break;
            }
            text.push_str(note);
            text.push_str(if note.ends_with(['.', '!', '?']) { " " } else { ". " });
        }
        let text = text.trim_end();
        (!text.is_empty()).then(|| text.to_owned())
    }

    /// Tells how the bands were matched.
    fn tell_matching(&mut self, how: &RecipeMatchingOwned) {
        let matched = &self.matched;
        if !matched.groups.is_empty() {
            let (tolerance, unit) = (matched.tolerance, matched.across.symbol());
            let which = if how.bands.is_empty() {
                "of one another"
            } else {
                "of the place asked for"
            };
            let line = format!("Bands within {tolerance} {unit} {which} count as one.");
            self.told.insert(0, line.replace("  ", " "));
        }
        if matched.not_asked.get() > 0 {
            self.told
                .push(format!("{} bands at other places than those asked for are not in it.", matched.not_asked.get()));
        }
        if matched.left_out.get() > 0 {
            let max = super::matched::BANDS_MAX;
            self.told
                .push(format!("{} more bands have no columns: there is room for {max}.", matched.left_out.get()));
        }
    }
}
