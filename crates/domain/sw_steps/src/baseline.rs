//! Takes a smooth baseline away.

use crate::drawn::{drawn, regions};
use crate::find::FindSettings;
use crate::line::{Field, Line, VALUES, at, columns, on_curve, refuse, refused, taken_away, turns};
use crate::words::{UNKNOWN, digits, doubtful, many, told, with_unit};
use core::f64::consts::TAU;
use eventfull_curve::{BaselineSettings as Method, Curve, MASKS_MAX, Unbased, find_bands_in_turns, remove_baseline_in_turns};
use eventfull_step_module::api::{DrawnAs, FindingsOwned, PlanOwned, RequestOwned, StepInfoOwned};
use eventfull_step_module::tables::{CellsOwned, ColumnOwned, DrawnRegionsOwned, NoteOwned};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings};
use exact_units::prefix::One;
use exact_units::units::Ratio;
use exact_units::{Fixed, Range};
use shrink_wrap::prelude::*;

/// The share of the work that the search for wide bands takes before the baseline.
const SEARCH_SHARE: f64 = 0.1;
/// The fewest rows a baseline bends over: over fewer it follows the noise.
const BEND_ROWS_MIN: f64 = 4.0;
/// The most, a little below what the greatest stiffness of the curve crate gives.
const BEND_ROWS_MAX: f64 = 198_000.0;
/// How many times the width goes into the curve where none is set.
const BENDS_USUAL: f64 = 3.0;
/// The fewest rows it bends over then: a share of a short curve is no wider than its bands.
const BEND_ROWS_USUAL: f64 = 100.0;

/// Settings of the baseline.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct BaselineSettings<'i> {
    /// How the baseline is found.
    pub method: BaselineMethod,
    /// The width the baseline bends over, more than 0, in the unit of the axis across. A band wider than half of it goes with
    /// the baseline in part: take more than twice the width of the widest band. Not set: a third of the curve, at least 100
    /// rows. Both stiff methods use it.
    pub width: Option<f64>,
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
    /// A stiff curve that weighs each row by the scatter below it (arPLS). It needs only the width.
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
            width: None,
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
        if let Some(width) = self.width.filter(|width| !width.is_finite() || *width <= 0.0) {
            return Err(("width", format!("The width is {width}, it must be more than 0.")));
        }
        // how stiff the width is depends on the rows
        Method::asls(1.0, self.asymmetry).map_err(at("asymmetry"))?;
        self.method(1.0).map(drop)
    }
}

impl BaselineSettingsOwned {
    /// Whether the method has a stiff curve, which bends over the width.
    fn is_stiff(&self) -> bool {
        matches!(self.method, BaselineMethod::Reweighted | BaselineMethod::Asymmetric)
    }

    /// The method without the regions, which need the axis.
    fn method(&self, stiffness: f64) -> Result<Method, Field> {
        let method = self.chosen(stiffness)?.tolerance(self.tolerance).map_err(at("tolerance"))?;
        match self.rounds_max {
            Some(rounds) => method.iterations_max(usize::from(rounds.get())).map_err(at("rounds_max")),
            None => Ok(method),
        }
    }

    /// The method chosen, with the numbers that only it has.
    fn chosen(&self, stiffness: f64) -> Result<Method, Field> {
        let degree = usize::from(self.degree.get());
        match self.method {
            BaselineMethod::Reweighted => Method::arpls(stiffness).map_err(at("width")),
            BaselineMethod::Asymmetric => Method::asls(stiffness, self.asymmetry).map_err(at("asymmetry")),
            BaselineMethod::Polynomial => Method::polynomial(degree).map_err(at("degree")),
            BaselineMethod::PolynomialUnder => Method::polynomial_under(degree).map_err(at("degree")),
            BaselineMethod::Unknown(_) => Err(("method", UNKNOWN.to_owned())),
        }
    }
}

/// What a stiff baseline bends over.
struct Bend {
    /// In the unit of the axis across.
    width: f64,
    /// The same as the curve crate takes it.
    stiffness: f64,
}

impl Bend {
    /// The bend that `own` sets for the rows of `line`, or the usual one.
    fn of(own: &BaselineSettingsOwned, line: &Line) -> StepResult<Self> {
        let steps = line.x.len().saturating_sub(1) as f64;
        // a curve of one row has no spacing: the method refuses it for its rows
        let spacing = line
            .ends()
            .map(|(first, last)| (last - first) / steps)
            .filter(|spacing| *spacing > 0.0)
            .unwrap_or(1.0);
        let usual = (steps / BENDS_USUAL).clamp(BEND_ROWS_USUAL, BEND_ROWS_MAX);
        let rows = own.width.map_or(usual, |width| width / spacing);
        if !(BEND_ROWS_MIN..=BEND_ROWS_MAX).contains(&rows) {
            let why = format!(
                "The width must lie between {} and {} here: {BEND_ROWS_MIN} and {BEND_ROWS_MAX} rows.",
                digits(BEND_ROWS_MIN * spacing),
                digits(BEND_ROWS_MAX * spacing)
            );
            return Err(refuse::<BaselineSettingsOwned>(("width", why)));
        }
        Ok(Self { width: rows * spacing, stiffness: stiffness(rows) })
    }
}

/// The stiffness at which a wave of this many rows is followed by half.
///
/// The penalty of a wave is the stiffness times the fourth power of its angle from row to row.
fn stiffness(rows: f64) -> f64 {
    let square = (rows / TAU) * (rows / TAU);
    square * square
}

/// The step.
pub(crate) struct Baseline;

impl Step for Baseline {
    fn info(&self) -> StepInfoOwned {
        on_curve::<BaselineSettingsOwned>(
            "baseline",
            "Take the baseline away",
            "Baseline",
            "Takes a smooth curve under the bands away. It misleads where a band is wider than half of what the baseline bends \
             over: a part of the band goes with it.",
            vec![drawn::<BaselineSettingsOwned>("left_out", DrawnAs::Regions, MASKS_MAX)],
        )
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (across, values) = columns(request)?;
        let own = settings(&request.settings)?;
        // the regions and the choices; the width is held against the rows
        method(&own, &across, 1.0)?;
        Ok(PlanOwned {
            tables: vec![taken_away("Without baseline", values, "baseline")],
            notes: vec![],
        })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let (across, _) = columns(&request)?;
            let own: BaselineSettingsOwned = settings(&request.settings)?;
            let line = Line::read(&mut desk).await?;
            let curve = line.curve()?;
            let (bend, method) = over_rows(&own, &line, &across)?;
            let mut notes = Vec::new();
            if let Some(bend) = &bend {
                notes.push(bends(&own, bend, &across));
                notes.extend(followed(&mut desk, &curve, &method, bend, &across).await);
            }
            let from = if bend.is_some() { SEARCH_SHARE } else { 0.0 };
            let run = remove_baseline_in_turns(&curve, &method);
            let made = turns(&mut desk, run, [from, 1.0]).await.map_err(|error| refused(VALUES, error))?;
            notes.insert(0, settled(&own, &made));
            let rows = [made.y, made.removed].map(|values| CellsOwned::numbers(line.as_rows(values)));
            desk.give(0, rows.into()).await;
            Ok(FindingsOwned { notes, ..FindingsOwned::default() })
        })
    }
}

/// The method the settings choose, over the column `across`.
fn method(own: &BaselineSettingsOwned, across: &ColumnOwned, stiffness: f64) -> StepResult<Method> {
    type Own = BaselineSettingsOwned;
    let mut method = own.method(stiffness).map_err(refuse::<Own>)?;
    for region in regions::<Own>("left_out", &own.left_out, across)? {
        method = method.without(region).map_err(at("left_out")).map_err(refuse::<Own>)?;
    }
    Ok(method)
}

/// The method over the rows of `line`, and what it bends over where it is a stiff one.
fn over_rows(own: &BaselineSettingsOwned, line: &Line, across: &ColumnOwned) -> StepResult<(Option<Bend>, Method)> {
    if !own.is_stiff() {
        return Ok((None, method(own, across, 1.0)?));
    }
    let bend = Bend::of(own, line)?;
    let method = method(own, across, bend.stiffness)?;
    Ok((Some(bend), method))
}

/// What the baseline bends over, and the stiffness that is.
fn bends(own: &BaselineSettingsOwned, bend: &Bend, across: &ColumnOwned) -> NoteOwned {
    let from = if own.width.is_some() {
        "as set"
    } else {
        "as follows from the length of the curve"
    };
    told(format!(
        "The baseline bends over {}, {from}. That is a stiffness of {}.",
        with_unit(bend.width, &across.unit),
        digits(bend.stiffness)
    ))
}

/// A warning where the curve has a band so wide that the baseline follows it, outside the regions left out.
async fn followed(desk: &mut Desk, curve: &Curve<'_>, method: &Method, bend: &Bend, across: &ColumnOwned) -> Option<NoteOwned> {
    let search = FindSettings::default().method().ok()?;
    // a curve too short to search is too short for the baseline, which says so
    let found = turns(desk, find_bands_in_turns(curve, &search), [0.0, SEARCH_SHARE]).await.ok()?;
    let is_left_out = |place: f64| method.masks().iter().any(|region| region.contains(place));
    let wide = found.bands.iter().filter(|band| band.width > bend.width / 2.0 && !is_left_out(band.centre));
    let widest = wide.max_by(|a, b| a.width.total_cmp(&b.width))?;
    Some(doubtful(format!(
        "What stands at {} is about {} wide, more than half of what the baseline bends over. If it is a band, a part of it went \
         with the baseline: set a greater width, or leave its region out.",
        with_unit(widest.centre, &across.unit),
        with_unit(widest.width, &across.unit)
    )))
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
