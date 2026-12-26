//! Divides a curve by a height or an area.

use crate::drawn::{drawn, region};
use crate::line::{Field, Line, VALUES, columns, curve_in, made, refuse, refused};
use crate::units::{derivative, product};
use crate::words::{UNKNOWN, figure, measure, sentence, told, with_unit};
use eventfull_curve::{CurveError, NormaliseTo as To, normalise};
use eventfull_step_module::api::{DrawnAs, FindingsOwned, OutputOwned, PlanOwned, Relation, RequestOwned, Rows, StepInfoOwned};
use eventfull_step_module::tables::{CellsOwned, ColumnOwned, JobErrorOwned, Place};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings, unfit};
use shrink_wrap::prelude::*;

/// Settings of the scale.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq, Default))]
pub struct NormaliseSettings<'i> {
    /// What becomes 1.
    pub to: NormaliseTo,
    /// The region whose height or area becomes 1, such as one band. The greatest value of the whole curve needs none.
    pub region: eventfull_step_module::tables::DrawnRegions<'i>,
}

/// What a curve is divided by.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default), ww_repr = unib32)]
pub enum NormaliseTo {
    /// The greatest value of the whole curve. A single spike sets it.
    #[default]
    Largest,
    /// The greatest value in the region.
    Height,
    /// The area of the region, down to 0.
    Area,
}

type Own = NormaliseSettingsOwned;

impl Group for NormaliseSettingsOwned {
    const ID: &'static str = "tech.vhrd.scopewright-steps.normalise";
    const LABEL: &'static str = "Scale";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::normalise::NormaliseSettings);

    fn check(&self) -> Result<(), Field> {
        match self.to {
            NormaliseTo::Unknown(_) => Err(("to", UNKNOWN.to_owned())),
            NormaliseTo::Largest | NormaliseTo::Height | NormaliseTo::Area => Ok(()),
        }
    }
}

/// The step.
pub(crate) struct Normalise;

impl Step for Normalise {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "normalise".into(),
            label: "Normalise".into(),
            about: "Divides the curve so that a height or an area becomes 1. Heights and areas count from 0, so it misleads \
                    where a baseline is still under the bands. Take the baseline away first."
                .into(),
            menu: "Scale".into(),
            settings: vec![Own::ID.into()],
            inputs: vec![curve_in()],
            drawn: vec![drawn::<Own>("region", DrawnAs::Regions, 1)],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (across, values) = columns(request)?;
        let to = divided_by(request, &across)?;
        let unit = match to {
            // the values over their area: one over the unit across
            To::Area(_) => derivative("", &across.unit, 1),
            To::Largest | To::Height(_) => String::new(),
        };
        let table = OutputOwned {
            name: "Normalised".into(),
            rows: Rows::Of { table: 0 },
            columns: vec![made(ColumnOwned { unit, ..values }, Relation::Replaces(VALUES))],
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let (across, values) = columns(&request)?;
            let to = divided_by(&request, &across)?;
            let line = Line::read(&mut desk).await?;
            let made = normalise(&line.curve()?, to).map_err(unfit_for)?;
            let (what, unit) = match to {
                To::Largest => ("the greatest value", values.unit),
                To::Height(_) => ("the greatest value in the region", values.unit),
                To::Area(_) => ("the area of the region", product(&values.unit, &across.unit)),
            };
            let text = format!(
                "Every value was divided by {what}, {}. It counts from 0: a baseline under the curve is part of it.",
                with_unit(made.divisor, &unit)
            );
            let divisor = figure("Divided by", &unit, Place::Table(0), measure(made.divisor, None));
            desk.give(0, vec![CellsOwned::numbers(line.as_rows(made.y))]).await;
            Ok(FindingsOwned {
                figures: divisor.into_iter().collect(),
                notes: vec![told(text)],
                ..FindingsOwned::default()
            })
        })
    }
}

/// What the curve is divided by, with the region where one is needed.
fn divided_by(request: &RequestOwned, across: &ColumnOwned) -> StepResult<To> {
    let own: Own = settings(&request.settings)?;
    let needed = || {
        let within = region::<Own>("region", &own.region, across)?;
        within.ok_or_else(|| refuse::<Own>(("region", "Draw the region whose height or area becomes 1.".to_owned())))
    };
    match own.to {
        NormaliseTo::Largest => Ok(To::Largest),
        NormaliseTo::Height => needed().map(To::Height),
        NormaliseTo::Area => needed().map(To::Area),
        NormaliseTo::Unknown(_) => Err(refuse::<Own>(("to", UNKNOWN.to_owned()))),
    }
}

fn unfit_for(error: CurveError) -> JobErrorOwned {
    match error {
        CurveError::Divisor(_) => unfit(
            Place::Column(VALUES),
            format!("{} Take the baseline away first, or draw a region above 0.", sentence(error)),
        ),
        other => refused(VALUES, other),
    }
}
