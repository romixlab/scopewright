//! What the steps of a recipe found, as a table: a row per number, with its error (DATA-20).
//!
//! A band has four numbers and so four rows. What was looked for and did not show has no number, only the most it can be.

use super::made::{Facts, Units, band_name, percent, subject};
use super::{name, source, table_at, track};
use crate::{OpenError, Opened, Origin};
use eventfull_dataset::TableSource as _;
use eventfull_export_host::api::{ColumnOwned, DataOwned, Kind, Role, TrackOwned};
use eventfull_export_host::{Cell, Rows, Source, SourceError};
use sw_api_types::DataPathOwned;
use sw_capture::Captures;
use sw_items::recipe::{RecipeBandOwned, RecipeMeasure, RecipeResultOwned, RecipeStepDoneOwned};
use sw_session_api::ExportRefused;

/// Why a table has none.
const NO_RECIPE: &str = "No recipe of steps made this table, so there are no bands and figures with it. Export its rows.";
/// Why the result of a recipe has none.
const NOTHING_FOUND: &str = "The steps that made this table found no band and no figure. Export its rows.";

/// Whether the table at `path` has findings.
pub(crate) fn check(captures: &Captures, path: &DataPathOwned) -> Result<(), OpenError> {
    match head(captures, path)? {
        Ok(_) => Ok(()),
        Err(_said_in_the_offers) => Err(OpenError::Refused(ExportRefused::NoFindings)),
    }
}

/// The findings of the table at `path` without their rows; else why it has none.
pub(crate) fn head(captures: &Captures, path: &DataPathOwned) -> Result<Result<TrackOwned, &'static str>, OpenError> {
    let table = table_at(captures, path)?;
    let Some(result) = sw_recipes::result(captures.store(), &path.0)? else {
        return Ok(Err(NO_RECIPE));
    };
    let found = found(&result, &Units(table.columns()));
    if found.is_empty() {
        return Ok(Err(NOTHING_FOUND));
    }
    Ok(Ok(track(captures, (path, String::new()), columns(), (found.len() as u64, Vec::new()))))
}

/// The findings of the table at `path`, which comes from `origin`.
pub(crate) fn open(captures: &Captures, path: &DataPathOwned, origin: &Origin) -> Result<Opened, OpenError> {
    let table = table_at(captures, path)?;
    let none = || OpenError::Refused(ExportRefused::NoFindings);
    let result = sw_recipes::result(captures.store(), &path.0)?.ok_or_else(none)?;
    let found = found(&result, &Units(table.columns()));
    if found.is_empty() {
        return Err(none());
    }
    let mut facts = Facts::begin(origin, path);
    facts.add_all(table.conditions().iter().map(super::condition));
    facts.add_how(captures.store(), path, &result);
    let columns = columns();
    let findings = Findings {
        rows: Rows::new(&columns),
        track: track(captures, (path, source(origin)), columns, (found.len() as u64, facts.end(origin))),
        found: found.into_iter(),
    };
    Ok(Opened::of(format!("{} findings", name(path)), Box::new(findings)))
}

/// One number that a step found.
struct Found {
    /// The place of its step, from 1.
    step: u16,
    says_step: String,
    what: &'static str,
    /// The name of the band or of the figure.
    says_name: String,
    /// What it is a number of: a column, a band; empty for all of the result.
    of: String,
    quantity: &'static str,
    number: Option<RecipeMeasure>,
    /// The most it can be, and the chance of that in percent.
    at_most: Option<(f64, f64)>,
    /// `None` where it is not known.
    unit: Option<String>,
}

/// Every number of `result`, in the order of its steps; `units` are those of the table made.
fn found(result: &RecipeResultOwned, units: &Units<'_>) -> Vec<Found> {
    result.done.iter().flat_map(|done| of_step(done, units)).collect()
}

fn of_step(done: &RecipeStepDoneOwned, units: &Units<'_>) -> Vec<Found> {
    let one = |what, quantity| Found {
        step: done.step.get().saturating_add(1),
        says_step: done.says_label.as_str().to_owned(),
        what,
        says_name: String::new(),
        of: String::new(),
        quantity,
        number: None,
        at_most: None,
        unit: None,
    };
    let mut all = Vec::new();
    for (at, band) in done.bands.iter().enumerate() {
        all.extend(of_band(band, units).map(|(quantity, number, unit)| Found {
            says_name: band_name(band, at),
            of: band.says_of.as_str().to_owned(),
            number: Some(number),
            unit,
            ..one("band", quantity)
        }));
    }
    all.extend(done.figures.iter().map(|figure| Found {
        says_name: figure.says_name.as_str().to_owned(),
        of: subject(&figure.about, done),
        number: Some(figure.number),
        unit: Some(figure.says_unit.as_str().to_owned()),
        ..one("figure", "value")
    }));
    all.extend(done.limits.iter().map(|limit| Found {
        says_name: limit.says_name.as_str().to_owned(),
        of: subject(&limit.about, done),
        at_most: Some((limit.at_most, percent(limit))),
        unit: Some(limit.says_unit.as_str().to_owned()),
        ..one("limit", "value")
    }));
    for mark in done.marks.iter() {
        let ends = match mark.to {
            Some(to) => vec![("from", mark.from), ("to", to)],
            None => vec![("place", mark.from)],
        };
        all.extend(ends.into_iter().map(|(quantity, value)| Found {
            says_name: mark.says_name.as_str().to_owned(),
            of: mark.says_across.as_str().to_owned(),
            number: Some(RecipeMeasure { value, error: None }),
            unit: units.of(&mark.says_across).map(str::to_owned),
            ..one("mark", quantity)
        }));
    }
    all
}

/// The four numbers of `band`, each with its unit.
fn of_band(band: &RecipeBandOwned, units: &Units<'_>) -> [(&'static str, RecipeMeasure, Option<String>); 4] {
    let across = units.of(&band.says_across).map(str::to_owned);
    let up = units.of(&band.says_of).map(str::to_owned);
    [
        ("place", band.place, across.clone()),
        ("width", band.width, across),
        ("height", band.height, up),
        ("area", band.area, units.of_area(band)),
    ]
}

/// The columns of the findings.
fn columns() -> Vec<ColumnOwned> {
    let text = Kind::Text { chars_max: None };
    let column = |name: &str, unit: &str, description: &str, kind: Kind| ColumnOwned {
        name: name.to_owned(),
        unit: unit.to_owned(),
        description: description.to_owned(),
        role: Role::Value,
        kind,
    };
    vec![
        column(
            "Step",
            "",
            "The place of the step in the recipe, from 1",
            Kind::Int { min: 1, max: u16::MAX.into() },
        ),
        column("Step name", "", "What the module of the step calls it", text),
        column("Kind", "", "band, figure, limit or mark", text),
        column("Name", "", "The band, the figure or the mark", text),
        column("Of", "", "The column or the band it is of; empty for all of the result", text),
        column("Quantity", "", "Which number of it; a width is the full one at half the height", text),
        column("Value", "", "The number, in the unit of its row", Kind::F64),
        column("Error", "", "One standard deviation; not recorded where the step gives none", Kind::F64),
        column("At most", "", "The most a number can be that was looked for and did not show", Kind::F64),
        column("Confidence", "%", "The chance that it is at most that", Kind::F64),
        column("Unit", "", "The unit of the value, its error and the most it can be", text),
    ]
}

/// The findings, a row each.
struct Findings {
    track: TrackOwned,
    rows: Rows,
    found: std::vec::IntoIter<Found>,
}

impl Source for Findings {
    fn track(&self) -> &TrackOwned {
        &self.track
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        while !self.rows.is_full() {
            let Some(found) = self.found.next() else { break };
            let number = |of: Option<f64>| of.map_or(Cell::Empty, Cell::F64);
            let error = found.number.map_or(Cell::Empty, |number| number.error.map_or(Cell::NotRecorded, Cell::F64));
            self.rows.push(&[
                Cell::Int(found.step.into()),
                Cell::Text(&found.says_step),
                Cell::Text(found.what),
                Cell::Text(&found.says_name),
                if found.of.is_empty() { Cell::Empty } else { Cell::Text(&found.of) },
                Cell::Text(found.quantity),
                number(found.number.map(|number| number.value)),
                error,
                number(found.at_most.map(|(most, _)| most)),
                number(found.at_most.map(|(_, percent)| percent)),
                found.unit.as_deref().map_or(Cell::NotRecorded, Cell::Text),
            ])?;
        }
        Ok(self.rows.take())
    }
}
