//! Reads a curve at other places.

use crate::line::{ACROSS, Field, Line, ROWS_MAX, VALUES, at, columns, curve_in, made, refuse, refused};
use crate::words::{UNKNOWN, doubtful, many, named, sentence, told, with_unit};
use eventfull_curve::{Between as Reading, CurveError, ResampleSettings as Method, Resampled, resample};
use eventfull_step_module::api::{
    FindingsOwned, InputInfoOwned, OutputOwned, PlanOwned, Relation, RequestOwned, RoleNeeded, Rows, StepInfoOwned,
};
use eventfull_step_module::tables::{CellsOwned, ColumnAt, ColumnOwned, JobErrorOwned, NoteOwned, Place};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, column, need, settings, unfit};
use shrink_wrap::prelude::*;

/// The axis of the table whose places are taken.
const PLACES: ColumnAt = ColumnAt { table: 1, column: 0 };

/// Settings of the new places.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Default))]
pub struct ResampleSettings {
    /// The distance from one place to the next, more than 0, in the unit of the axis across. The first place is the lowest of
    /// the curve. Not used where a second table gives the places.
    pub step: f64,
    /// How the curve is read between two rows.
    pub between: Between,
}

/// How a curve is read between two rows.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default), ww_repr = unib32)]
pub enum Between {
    /// On the straight line between them. It cuts the round top of a band with few rows.
    #[default]
    Straight,
    /// On a smooth curve that never goes past the two rows. It keeps the round top of a band.
    Cubic,
}

impl Group for ResampleSettings {
    const ID: &'static str = "tech.vhrd.scopewright-steps.resample";
    const LABEL: &'static str = "Places";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::resample::ResampleSettings);

    fn check(&self) -> Result<(), Field> {
        self.reading()?;
        // 0 is a step not given yet: it is asked for where no table gives the places
        if self.step.abs() > 0.0 || self.step.is_nan() {
            Method::every(self.step).map_err(at("step"))?;
        }
        Ok(())
    }
}

impl ResampleSettings {
    fn reading(&self) -> Result<Reading, Field> {
        match self.between {
            Between::Straight => Ok(Reading::Straight),
            Between::Cubic => Ok(Reading::Cubic),
            Between::Unknown(_) => Err(("between", UNKNOWN.to_owned())),
        }
    }

    fn every(&self) -> StepResult<Method> {
        if self.step.abs() > 0.0 {
            return Method::every(self.step).map_err(at("step")).map_err(refuse::<Self>);
        }
        let why = "Give the distance from one place to the next, or a second table whose places are taken.";
        Err(refuse::<Self>(("step", why.to_owned())))
    }
}

/// The step.
pub(crate) struct Resample;

impl Step for Resample {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "resample".into(),
            label: "Read at other places".into(),
            about: "Reads the curve at even places, or at those of another curve. It misleads where the new places are farther apart: \
                    a narrow band falls between them. Smooth first. Errors of a fit to the result are too small."
                .into(),
            menu: "Range".into(),
            settings: vec![ResampleSettings::ID.into()],
            inputs: vec![
                curve_in(),
                InputInfoOwned {
                    label: "Places of another curve".into(),
                    tables_min: 0,
                    tables_max: 1,
                    needs: vec![need("Axis across", RoleNeeded::Independent)],
                },
            ],
            drawn: vec![],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (across, values) = columns(request)?;
        let own: ResampleSettings = settings(&request.settings)?;
        let rows = match request.tables.get(1) {
            Some(places) => {
                same_axis(&across, column(request, PLACES)?)?;
                Some(places.rows)
            }
            None => own.every().map(|_| None)?,
        };
        let lost = ColumnOwned { name: named(&values.name, "lost"), ..values.clone() };
        let read = OutputOwned {
            name: "At other places".into(),
            rows: Rows::Own { rows },
            columns: vec![made(across, Relation::Replaces(ACROSS)), made(values, Relation::Replaces(VALUES))],
            conditions: vec![],
        };
        let lost = OutputOwned {
            name: "Lost between the places".into(),
            rows: Rows::Of { table: 0 },
            columns: vec![made(lost, Relation::TakenFrom(VALUES))],
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![read, lost], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let across = columns(&request)?.0;
            let own: ResampleSettings = settings(&request.settings)?;
            let mut tables = desk.numbers(2 * ROWS_MAX).await?.into_iter();
            let line = Line::of(tables.next().unwrap_or_default());
            let places = tables.next().map(Line::of);
            let made = read_at(&own, &line, places.as_ref())?;
            let notes = notes(&line, &made, &across);
            // the new rows run as those of the table that gave their places
            let order = places.as_ref().unwrap_or(&line);
            let rows = [made.x, made.y].map(|values| CellsOwned::numbers(order.as_rows(values)));
            desk.give(0, rows.into()).await;
            desk.give(1, vec![CellsOwned::numbers(line.as_rows(made.removed))]).await;
            Ok(FindingsOwned { notes, ..FindingsOwned::default() })
        })
    }
}

/// The curve of `line` at `places`, or at those of the settings where no table gives them.
fn read_at(own: &ResampleSettings, line: &Line, places: Option<&Line>) -> StepResult<Resampled> {
    let reading = own.reading().map_err(refuse::<ResampleSettings>)?;
    let method = match places {
        Some(places) => Method::at(&places.x).map_err(|error| places.no_curve(PLACES, error))?,
        None => own.every()?,
    };
    let made = resample(&line.curve()?, &method.between(reading)).map_err(|error| unfit_for(places.is_none(), error))?;
    if made.y.iter().all(|y| y.is_nan()) {
        let why = "No place gets a value: all are beyond the ends of the curve or beside a missing cell.";
        return Err(unfit(Place::Column(if places.is_some() { PLACES } else { VALUES }), why));
    }
    Ok(made)
}

/// Refuses places in another unit than the curve's.
fn same_axis(across: &ColumnOwned, places: &ColumnOwned) -> StepResult<()> {
    if across.unit == places.unit {
        return Ok(());
    }
    let why = format!("These places are in \"{}\", and those of the curve in \"{}\".", places.unit, across.unit);
    Err(unfit(Place::Column(PLACES), why))
}

/// Why the curve was not read: a step that gives too many places or none that rise, or too few rows.
fn unfit_for(is_by_step: bool, error: CurveError) -> JobErrorOwned {
    match error {
        CurveError::TooMany { .. } if is_by_step => {
            let why = format!("{} Take a longer step.", sentence(error));
            refuse::<ResampleSettings>(("step", why))
        }
        CurveError::NotRising { .. } if is_by_step => {
            let why = "The step is too short: the numbers of the axis cannot tell one place from the next.";
            refuse::<ResampleSettings>(("step", why.to_owned()))
        }
        other => refused(VALUES, other),
    }
}

fn notes(line: &Line, made: &Resampled, across: &ColumnOwned) -> Vec<NoteOwned> {
    let mut notes = vec![told(format!(
        "The curve was read at {}. Neighbouring ones share the noise of the same old rows, so the errors of a fit to them are too \
         small.",
        many(made.x.len(), "place")
    ))];
    let empty = made.y.iter().filter(|y| y.is_nan()).count();
    if empty > 0 {
        notes.push(doubtful(format!(
            "{} no value: beyond the ends of the curve or beside a missing cell.",
            if empty == 1 {
                "1 place has".to_owned()
            } else {
                format!("{empty} places have")
            }
        )));
    }
    if let (Some(before), Some(after)) = (spacing(&line.x), spacing(&made.x))
        && after > before * 1.001
    {
        notes.push(doubtful(format!(
            "The new places are {} apart, the old ones {} on average. What is narrower is lost, and nothing was averaged: smooth \
             the curve first.",
            with_unit(after, &across.unit),
            with_unit(before, &across.unit)
        )));
    }
    notes
}

/// The mean distance of rising places; None for fewer than two.
fn spacing(x: &[f64]) -> Option<f64> {
    let (first, last) = x.first().zip(x.last())?;
    let steps = x.len().checked_sub(1).filter(|steps| *steps > 0)?;
    Some((last - first) / steps as f64)
}
