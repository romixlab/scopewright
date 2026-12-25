//! Takes a smooth baseline away.

use crate::drawn::{drawn, regions};
use crate::line::{Field, Line, at, columns, curve_in, refuse, taken_away, through};
use crate::words::{UNKNOWN, digits, doubtful, many, told};
use eventfull_curve::{BaselineSettings as Method, MASKS_MAX, Unbased, remove_baseline_in_turns};
use eventfull_step_module::api::{DrawnAs, FindingsOwned, PlanOwned, RequestOwned, StepInfoOwned};
use eventfull_step_module::tables::{CellsOwned, ColumnOwned, DrawnRegionsOwned, NoteOwned};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings};
use exact_units::prefix::One;
use exact_units::units::Ratio;
use exact_units::{Fixed, Range};
use shrink_wrap::prelude::*;

/// Settings of the baseline.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct BaselineSettings<'i> {
    /// How the baseline is found.
    pub method: BaselineMethod,
    /// How stiff the baseline is, more than 0 and at most 1e18, often 1e4 to 1e8. Too soft a one follows wide bands and
    /// takes a part of them away. A curve with twice the rows needs 16 times as much. Both stiff methods use it.
    pub stiffness: f64,
    /// How much a row above the baseline counts, between 0 and 0.5, often 0.001 to 0.05. Only the asymmetric method uses it.
    pub asymmetry: f64,
    /// The highest power of the polynomial. A high one swings at the ends and follows wide bands. Only the two polynomials use
    /// it.
    pub degree: Fixed<Ratio, One, u8, Range<0, 12>>,
    /// The most rounds of the search. Not set: 50, and 250 for a polynomial under the curve. A polynomial through the curve
    /// needs one.
    pub rounds_max: Option<Fixed<Ratio, One, u16, Range<1, 1000>>>,
    /// The change from one round to the next, as a share, that ends the search, between 0 and 1. A greater one ends earlier.
    pub tolerance: f64,
    /// Regions the baseline does not look at, such as wide bands. It is drawn across them.
    pub left_out: eventfull_step_module::tables::DrawnRegions<'i>,
}

/// How a baseline is found.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default), ww_repr = unib32)]
pub enum BaselineMethod {
    /// A stiff curve that weighs each row by the scatter below it (arPLS). It needs only the stiffness.
    #[default]
    Reweighted,
    /// A stiff curve for which rows above it count little (AsLS), by the asymmetry.
    Asymmetric,
    /// A polynomial through all rows that are not left out. Leave every band out.
    Polynomial,
    /// A polynomial pressed under the bands round by round.
    PolynomialUnder,
}

impl Default for BaselineSettingsOwned {
    fn default() -> Self {
        Self {
            method: BaselineMethod::Reweighted,
            stiffness: 1e5,
            asymmetry: 0.01,
            degree: Fixed::<_, _, u8, _>::bounded(3),
            rounds_max: None,
            tolerance: 1e-3,
            left_out: DrawnRegionsOwned::default(),
        }
    }
}

impl Group for BaselineSettingsOwned {
    const ID: &'static str = "tech.vhrd.scopewright-steps.baseline";
    const LABEL: &'static str = "Baseline";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::baseline::BaselineSettings);

    fn check(&self) -> Result<(), Field> {
        // a field the method does not use is checked too: it is used as soon as another one is chosen
        Method::arpls(self.stiffness).map_err(at("stiffness"))?;
        Method::asls(self.stiffness, self.asymmetry).map_err(at("asymmetry"))?;
        self.method().map(drop)
    }
}

impl BaselineSettingsOwned {
    /// The method without the regions, which need the axis.
    fn method(&self) -> Result<Method, Field> {
        let degree = usize::from(self.degree.get());
        let method = match self.method {
            BaselineMethod::Reweighted => Method::arpls(self.stiffness).map_err(at("stiffness"))?,
            BaselineMethod::Asymmetric => Method::asls(self.stiffness, self.asymmetry).map_err(at("asymmetry"))?,
            BaselineMethod::Polynomial => Method::polynomial(degree).map_err(at("degree"))?,
            BaselineMethod::PolynomialUnder => Method::polynomial_under(degree).map_err(at("degree"))?,
            BaselineMethod::Unknown(_) => return Err(("method", UNKNOWN.to_owned())),
        };
        let method = method.tolerance(self.tolerance).map_err(at("tolerance"))?;
        match self.rounds_max {
            Some(rounds) => method.iterations_max(usize::from(rounds.get())).map_err(at("rounds_max")),
            None => Ok(method),
        }
    }
}

/// The step.
pub(crate) struct Baseline;

impl Step for Baseline {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "baseline".into(),
            label: "Take the baseline away".into(),
            about: "Takes a smooth curve under the bands away. It misleads where a band is about as wide as the baseline bends: \
                    a part of the band goes with it."
                .into(),
            menu: "Baseline".into(),
            settings: vec![BaselineSettingsOwned::ID.into()],
            inputs: vec![curve_in()],
            drawn: vec![drawn::<BaselineSettingsOwned>("left_out", DrawnAs::Regions, MASKS_MAX)],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (across, values) = columns(request)?;
        method(request, &across)?;
        Ok(PlanOwned {
            tables: vec![taken_away("Without baseline", values, "baseline")],
            notes: vec![],
        })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let (own, method) = method(&request, &columns(&request)?.0)?;
            let line = Line::read(&mut desk).await?;
            let made = through(&mut desk, remove_baseline_in_turns(&line.curve()?, &method)).await?;
            let notes = vec![settled(&own, &made)];
            let rows = [made.y, made.removed].map(|values| CellsOwned::numbers(line.as_rows(values)));
            desk.give(0, rows.into()).await;
            Ok(FindingsOwned { notes, ..FindingsOwned::default() })
        })
    }
}

/// The method the request's settings choose, over the column `across`.
fn method(request: &RequestOwned, across: &ColumnOwned) -> StepResult<(BaselineSettingsOwned, Method)> {
    type Own = BaselineSettingsOwned;
    let own: Own = settings(&request.settings)?;
    let mut method = own.method().map_err(refuse::<Own>)?;
    for region in regions::<Own>("left_out", &own.left_out, across)? {
        method = method.without(region).map_err(at("left_out")).map_err(refuse::<Own>)?;
    }
    Ok((own, method))
}

/// Whether the rounds came to an end by themselves.
fn settled(own: &BaselineSettingsOwned, made: &Unbased) -> NoteOwned {
    let rounds = many(made.iterations, "round");
    if own.method == BaselineMethod::Polynomial {
        return told("The baseline is the polynomial nearest to all rows that were not left out. A band among them pulls it up.");
    }
    if made.converged {
        return told(format!("The baseline settled after {rounds}."));
    }
    doubtful(format!(
        "The baseline did not settle: after {rounds} it still changed by more than {} of itself, or too few rows lay below it. \
         Look at it before you rely on it, or allow more rounds.",
        digits(own.tolerance)
    ))
}
