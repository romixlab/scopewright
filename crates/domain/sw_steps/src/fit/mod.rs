//! Fits bands, and a baseline with them, to a curve.

mod found;
mod listed;
mod start;

use crate::drawn::{drawn, region, same_unit};
use crate::find::FindSettings;
use crate::line::{Field, Line, VALUES, at, columns, curve_in, made, refuse, refused, turns};
use crate::words::{UNKNOWN, many, named};
use eventfull_curve::{BANDS_MAX, CurveError, Fit, FitSettings as Method, Noise, Region, Shape, fit_bands_in_turns};
use eventfull_step_module::api::{
    DrawnAs, FindingsOwned, OutputColumnOwned, OutputOwned, PlanOwned, Relation, RequestOwned, Rows, StepInfoOwned,
};
use eventfull_step_module::tables::{CellsOwned, ColumnOwned, DrawnBand, DrawnBandsOwned, DrawnRegionsOwned, JobErrorOwned};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings};
use exact_units::prefix::One;
use exact_units::units::{Item, Ratio};
use exact_units::{Count, Fixed, Range};
use shrink_wrap::prelude::*;

/// The share of the work a search for bands takes before the fit.
const SEARCH_SHARE: f64 = 0.1;

/// Settings of the fit.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct FitSettings<'i> {
    /// The bands the fit starts from, each near a real one. None drawn: it starts from those that the search for bands finds.
    /// With bands drawn, a curve of each comes out.
    pub start: eventfull_step_module::tables::DrawnBands<'i>,
    /// Where the bands are fitted, with some of the curve on both sides of them, at most 131072 rows. None drawn: the whole
    /// curve.
    pub region: eventfull_step_module::tables::DrawnRegions<'i>,
    /// The shape of every band.
    pub shape: BandShape,
    /// The highest power of a baseline fitted with the bands: 0 a constant, 1 a line. Not set: none, for a curve whose
    /// baseline was taken away. A high one takes the feet of wide bands.
    pub baseline: Option<Fixed<Ratio, One, u8, Range<0, 8>>>,
    /// The standard deviation of the noise of one row, more than 0, in the unit of the values. Not set: it is taken from the
    /// scatter of the curve about the fit, which also counts what the shapes do not fit.
    pub noise: Option<f64>,
    /// How far a band may move from its start, more than 0, in the unit of the axis across. Not set: anywhere in the region.
    pub moves_most: Option<f64>,
    /// The least full width of a band at half its height, more than 0, in the unit of the axis across. A start below it is
    /// moved to it. For a Voigt band it holds for the Gauss part. Not set: one row, and a hundredth of one for that
    /// part.
    pub width_least: Option<f64>,
    /// The greatest full width of a band at half its height, more than the least, in the unit of the axis across. A start above
    /// it is moved to it. For a Voigt band it holds for each of its two parts. Not set: twice the region.
    pub width_most: Option<f64>,
    /// The band that the ratios of heights and areas are given over, by its number, 1 the first. Not set: the highest.
    pub reference: Option<Count<Item, u8, Range<1, 64>>>,
    /// Lets bands point down too. Off: no height falls below 0.
    pub falls: bool,
    /// The most rounds of the fit. More help only where a note says that the rounds ran out.
    pub rounds_max: Fixed<Ratio, One, u16, Range<1, 10000>>,
    /// Gives the bands as a table too, a row for each with its errors. In a recipe that table goes on to the next step in the
    /// place of the curve, for a step that works on bands. The curves of the fit are kept beside it.
    pub bands_table: bool,
}

/// The shape of a band.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default), ww_repr = unib32)]
pub enum BandShape {
    /// Lorentz: wide feet, as a band has that only its lifetime widens.
    #[default]
    Lorentz,
    /// Gauss: narrow feet, as disorder and many slits make.
    Gauss,
    /// A sum of a Lorentz and a Gauss band of the same width. Its share of Lorentz comes out too.
    PseudoVoigt,
    /// A Lorentz band widened by a Gauss one, such as by the slit. The widths of both parts come out too.
    Voigt,
}

impl Default for FitSettingsOwned {
    fn default() -> Self {
        Self {
            start: DrawnBandsOwned::default(),
            region: DrawnRegionsOwned::default(),
            shape: BandShape::Lorentz,
            baseline: Some(Fixed::<_, _, u8, _>::bounded(1)),
            noise: None,
            moves_most: None,
            width_least: None,
            width_most: None,
            reference: None,
            falls: false,
            rounds_max: Fixed::<_, _, u16, _>::bounded(200),
            bands_table: false,
        }
    }
}

type Own = FitSettingsOwned;

impl Group for FitSettingsOwned {
    const ID: &'static str = "tech.vhrd.scopewright-steps.fit";
    const LABEL: &'static str = "Fit of bands";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::fit::FitSettings);

    fn check(&self) -> Result<(), Field> {
        shape_of(self.shape)?;
        let lengths = [
            ("noise", "The noise", self.noise),
            ("moves_most", "The way a band may move", self.moves_most),
            ("width_least", "The least width", self.width_least),
            ("width_most", "The greatest width", self.width_most),
        ];
        for (field, what, given) in lengths {
            if let Some(given) = given.filter(|given| !given.is_finite() || *given <= 0.0) {
                return Err((field, format!("{what} is {given}, it must be more than 0.")));
            }
        }
        if let (Some(least), Some(most)) = (self.width_least, self.width_most)
            && most <= least
        {
            return Err(("width_most", "The greatest width must be more than the least.".to_owned()));
        }
        if self.start.bands.len() > BANDS_MAX {
            return Err(("start", format!("A fit takes at most {BANDS_MAX} bands.")));
        }
        Ok(())
    }
}

impl FitSettingsOwned {
    /// Refuses a reference that is none of so many `bands`.
    fn refers(&self, bands: usize) -> Result<(), Field> {
        match self.reference.map(|band| band.get()) {
            Some(band) if usize::from(band) > bands => Err((
                "reference",
                format!("There is no band {band} to give the ratios over: the fit has {}.", many(bands, "band")),
            )),
            _ => Ok(()),
        }
    }
}

/// The shape as the curve crate takes it.
pub(crate) fn shape_of(shape: BandShape) -> Result<Shape, Field> {
    match shape {
        BandShape::Lorentz => Ok(Shape::Lorentz),
        BandShape::Gauss => Ok(Shape::Gauss),
        BandShape::PseudoVoigt => Ok(Shape::PseudoVoigt),
        BandShape::Voigt => Ok(Shape::Voigt),
        BandShape::Unknown(_) => Err(("shape", UNKNOWN.to_owned())),
    }
}

/// The step.
pub(crate) struct FitBands;

/// Gives the table of the bands, where it is asked for.
async fn give_bands(desk: &mut Desk, bands: Option<Vec<CellsOwned>>) {
    if let Some(bands) = bands {
        desk.give(1, bands).await;
    }
}

impl Step for FitBands {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "fit".into(),
            label: "Fit bands".into(),
            about: "Fits bands and a baseline together, with errors, areas and ratios. It misleads where the shape or the number of \
                    bands is wrong: the fit still converges. Look at the rest. After smoothing the errors are too small."
                .into(),
            menu: "Bands".into(),
            settings: vec![Own::ID.into(), FindSettings::ID.into()],
            inputs: vec![curve_in()],
            drawn: vec![
                drawn::<Own>("start", DrawnAs::Bands, BANDS_MAX),
                drawn::<Own>("region", DrawnAs::Regions, 1),
            ],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (across, values) = columns(request)?;
        let (own, _) = own(request, &across)?;
        let table = OutputOwned {
            name: "Fit".into(),
            rows: Rows::Of { table: 0 },
            columns: out(&own, &values),
            conditions: vec![],
        };
        let bands = own.bands_table.then(|| listed::table(&across, &values));
        Ok(PlanOwned {
            tables: [table].into_iter().chain(bands).collect(),
            notes: vec![],
        })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let (across, values) = columns(&request)?;
            let (own, within) = own(&request, &across)?;
            let line = Line::read(&mut desk).await?;
            let curve = line.curve()?;
            let started = start::bands(&mut desk, &request, &own, &curve, within).await?;
            own.refers(started.bands.len()).map_err(refuse::<Own>)?;
            let looked = found::Looked {
                found: started.found,
                spacing: started.spacing,
                length: started.length,
            };
            let method = method(&own, started.bands, within)?;
            let noise = own.noise.map_or(Noise::FromResiduals, Noise::Same);
            let from = if looked.found.is_some() { SEARCH_SHARE } else { 0.0 };
            let run = fit_bands_in_turns(&curve, &method, noise);
            let fit = turns(&mut desk, run, [from, 1.0]).await.map_err(unfit_for)?;
            let findings = found::findings(&fit, &own, &looked, &across, &values);
            let bands = own.bands_table.then(|| listed::cells(&fit, &own));
            let rows = rows(&own, &line, fit);
            desk.give(0, rows.into_iter().map(|values| CellsOwned::numbers(line.as_rows(values))).collect())
                .await;
            give_bands(&mut desk, bands).await;
            Ok(findings)
        })
    }
}

/// The settings, held against the axis, and the region of the fit.
fn own(request: &RequestOwned, across: &ColumnOwned) -> StepResult<(Own, Option<Region>)> {
    let own: Own = settings(&request.settings)?;
    if own.start.bands.is_empty() {
        settings::<FindSettings>(&request.settings)?;
    } else {
        same_unit::<Own>("start", &own.start.unit, across)?;
        own.refers(own.start.bands.len()).map_err(refuse::<Own>)?;
    }
    let within = region::<Own>("region", &own.region, across)?;
    for (band, place) in own.start.bands.iter().zip(1_usize..) {
        if let Some(why) = unusable(band, within, own.falls) {
            return Err(refuse::<Own>(("start", format!("Band {place} {why}"))));
        }
    }
    Ok((own, within))
}

/// Why no fit can start from `band`; None where one can.
fn unusable(band: &DrawnBand, within: Option<Region>, falls: bool) -> Option<&'static str> {
    if !band.place.is_finite() || within.is_some_and(|region| !region.contains(band.place)) {
        return Some("is outside the region of the fit. Move it or take it out.");
    }
    if !band.width.is_finite() || band.width <= 0.0 {
        return Some("has no width. Draw it again.");
    }
    match band.height {
        Some(height) if !height.is_finite() => Some("has a height that is no number. Draw it again."),
        Some(height) if height <= 0.0 && !falls => Some("does not point up. Let bands point down too, or draw it again."),
        _ => None,
    }
}

/// The columns that come out, in the order of [rows].
fn out(own: &Own, values: &ColumnOwned) -> Vec<OutputColumnOwned> {
    let column = |what: &str, relation| made(ColumnOwned { name: named(&values.name, what), ..values.clone() }, relation);
    let mut columns = vec![column("fit", Relation::Over(VALUES)), column("rest", Relation::New)];
    if own.baseline.is_some() {
        columns.push(column("fitted baseline", Relation::Over(VALUES)));
    }
    let bands = (1..=own.start.bands.len()).map(|band| column(&format!("band {band}"), Relation::Over(VALUES)));
    columns.extend(bands);
    columns
}

/// The cells of the columns of [out], over rising places. A band stands on the baseline, so that it lies on the curve.
fn rows(own: &Own, line: &Line, fit: Fit) -> Vec<Vec<f64>> {
    let on_baseline =
        |band: Vec<f64>| -> Vec<f64> { band.iter().zip(&fit.baseline_curve).map(|(band, baseline)| band + baseline).collect() };
    // bands found by the search have no columns: their number was not known before
    let bands: Vec<Vec<f64>> = fit.bands.iter().take(own.start.bands.len()).map(|band| on_baseline(band.at(&line.x))).collect();
    let mut rows = vec![fit.fitted, fit.residuals];
    if own.baseline.is_some() {
        rows.push(fit.baseline_curve);
    }
    rows.extend(bands);
    rows
}

/// The fit as the curve crate takes it.
fn method(own: &Own, bands: Vec<eventfull_curve::Band>, within: Option<Region>) -> StepResult<Method> {
    let refuse = refuse::<Own>;
    let method = Method::new(bands).map_err(at("start")).map_err(refuse)?;
    let method = method.iterations_max(usize::from(own.rounds_max.get()));
    let method = method.map_err(at("rounds_max")).map_err(refuse)?;
    let method = match own.baseline {
        Some(degree) => method.baseline(usize::from(degree.get())).map_err(at("baseline")).map_err(refuse)?,
        None => method,
    };
    Ok(match within {
        Some(region) => method.region(region),
        None => method,
    })
}

/// Why the fit did not start.
fn unfit_for(error: CurveError) -> JobErrorOwned {
    match error {
        CurveError::Setting { name: "the noise", .. } => refuse::<Own>(at("noise")(error)),
        CurveError::Setting { .. } => refuse::<Own>(at("start")(error)),
        CurveError::TooMany { .. } => refuse::<Own>(at("region")(error)),
        other => refused(VALUES, other),
    }
}
