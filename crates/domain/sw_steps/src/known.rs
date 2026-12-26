//! Asks a curve for one band at a known place: its height, or the greatest height that can hide there.

use crate::drawn::{drawn, regions, same_unit};
use crate::fit::{BandShape, shape_of};
use crate::line::{ACROSS, Field, Line, ROWS_MAX, VALUES, at, columns, curve_in, made, refuse, refused, turns};
use crate::units::product;
use crate::words::{cut, digits, doubtful, many, measure, named, told, with_unit};
use eventfull_curve::{Answer, CurveError, KnownBand, KnownBandSettings as Method, Noise, SURROUNDINGS_MIN, known_band_in_turns};
use eventfull_step_module::api::{
    DrawnAs, FindingsOwned, LimitOwned, NeedOwned, OutputOwned, PlanOwned, Relation, RequestOwned, RoleNeeded, Rows, StepInfoOwned,
};
use eventfull_step_module::tables::{
    BandOwned, CellsOwned, ColumnAt, ColumnOwned, DrawnBand, DrawnBandsOwned, DrawnRegionsOwned, JobErrorOwned, NAME_MAX, NoteOwned, Place,
};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, need, settings, unfit};
use exact_units::prefix::One;
use exact_units::units::{Item, Ratio};
use exact_units::{Count, Fixed, Ppm, Range};
use shrink_wrap::prelude::*;

/// The error of each value, the third need: it may be left out.
const ERRORS: ColumnAt = ColumnAt { table: 0, column: 2 };
/// The fewest rows a band is wide where a spike of two rows does not pass for it.
const BAND_ROWS_MIN: f64 = 5.0;
/// So many times the error by the noise, and the surroundings of the band are worth a word.
const ROUGH_MIN: f64 = 1.5;
/// All, in ppm.
const ALL_PPM: f64 = 1e6;

// spirit-level: allow(dead-pub) it defines the message; std code takes the owned type made from it
/// Settings of the question for a band.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct KnownSettings<'i> {
    /// The band: where it is known to be, and how wide. Its height is what the step finds.
    pub band: eventfull_step_module::tables::DrawnBands<'i>,
    /// The shape of the band.
    pub shape: BandShape,
    /// Regions with other bands. Their rows do not count, and nothing there is taken for noise.
    pub left_out: eventfull_step_module::tables::DrawnRegions<'i>,
    /// How much of the curve counts on each side of the band, in widths of the band, 1.5 to 100.
    pub reach: f64,
    /// The highest power of the baseline beneath the band: 0 a constant, 1 a line. A high one follows the band itself.
    pub baseline: Fixed<Ratio, One, u8, Range<0, 8>>,
    /// At how many places on each side the same band is asked for, to see what a ripple or a rough baseline gives there. 0: the
    /// error rests on the noise alone.
    pub places_beside: Count<Item, u8, Range<0, 32>>,
    /// The noise of each row, one standard deviation in the unit of the values. Not set: the column of errors, or else the
    /// scatter about the fit.
    pub noise: Option<f64>,
    /// The chance that a limit holds, 0.5 to 0.9999.
    pub confidence: f64,
}

impl Default for KnownSettingsOwned {
    fn default() -> Self {
        Self {
            band: DrawnBandsOwned::default(),
            shape: BandShape::Lorentz,
            left_out: DrawnRegionsOwned::default(),
            reach: 4.0,
            baseline: Fixed::<_, _, u8, _>::bounded(2),
            places_beside: Count::<_, u8, _>::bounded(8),
            noise: None,
            confidence: 0.95,
        }
    }
}

type Own = KnownSettingsOwned;

impl Group for KnownSettingsOwned {
    const ID: &'static str = "tech.vhrd.scopewright-steps.known";
    const LABEL: &'static str = "Band at a known place";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::known::KnownSettings);

    fn check(&self) -> Result<(), Field> {
        // any band will do here: the drawn one is held against the axis later
        self.method(&DrawnBand { place: 0.0, width: 1.0, height: None })?;
        match self.noise {
            Some(noise) if !noise.is_finite() || noise <= 0.0 => Err(("noise", format!("The noise is {noise}, it must be more than 0."))),
            _ => Ok(()),
        }
    }
}

impl KnownSettingsOwned {
    /// The question as the curve crate takes it, without what is left out.
    fn method(&self, band: &DrawnBand) -> Result<Method, Field> {
        Method::new(shape_of(self.shape)?, band.place, band.width)
            .map_err(at("band"))?
            .reach(self.reach)
            .map_err(at("reach"))?
            .baseline(usize::from(self.baseline.get()))
            .map_err(at("baseline"))?
            .surroundings(usize::from(self.places_beside.get()))
            .map_err(at("places_beside"))?
            .confidence(self.confidence)
            .map_err(at("confidence"))
    }
}

/// The step.
pub(crate) struct Known;

impl Step for Known {
    fn info(&self) -> StepInfoOwned {
        let errors = NeedOwned {
            columns_min: 0,
            ..need("Errors of the values", RoleNeeded::ErrorOf)
        };
        let mut curve = curve_in();
        curve.needs.push(errors);
        StepInfoOwned {
            id: "known".into(),
            label: "Band at a known place".into(),
            about: "Asks how high a band of a known place and width is. It gives the height, or the greatest height that can hide \
                    there. It misleads where the place or the width is wrong, or another band is near: leave that one out."
                .into(),
            menu: "Bands".into(),
            settings: vec![Own::ID.into()],
            inputs: vec![curve],
            drawn: vec![
                drawn::<Own>("band", DrawnAs::Bands, 1),
                drawn::<Own>("left_out", DrawnAs::Regions, eventfull_curve::MASKS_MAX),
            ],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (across, values) = columns(request)?;
        asked(request, &across)?;
        let column = |what: &str| made(ColumnOwned { name: named(&values.name, what), ..values.clone() }, Relation::Over(VALUES));
        let table = OutputOwned {
            name: "Known band".into(),
            rows: Rows::Of { table: 0 },
            columns: vec![column("with the band"), column("under the band")],
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let (across, values) = columns(&request)?;
            let (own, band, method) = asked(&request, &across)?;
            let mut read = desk.numbers(ROWS_MAX).await?.into_iter().next().unwrap_or_default();
            let errors = (read.len() > 2).then(|| read.swap_remove(2));
            let line = Line::of(read);
            let curve = line.curve()?;
            let errors = match own.noise {
                None => errors.map(|errors| line.as_rows(errors)),
                Some(_) => None,
            };
            let noise = match (own.noise, &errors) {
                (Some(noise), _) => Noise::Same(noise),
                (None, Some(errors)) => Noise::PerRow(errors),
                (None, None) => Noise::FromResiduals,
            };
            let rests_on = basis(&noise);
            let run = known_band_in_turns(&curve, &method, noise);
            let found = turns(&mut desk, run, [0.0, 1.0]).await.map_err(unanswered)?;
            let spacing = line.ends().map_or(0.0, |(from, to)| (to - from) / (line.x.len().max(2) - 1) as f64);
            let said = Said {
                own: &own,
                band,
                rests_on,
                spacing,
                across: &across,
                values: &values,
            };
            let findings = said.findings(&found);
            let rows = [found.fitted, found.baseline];
            desk.give(0, rows.into_iter().map(|values| CellsOwned::numbers(line.as_rows(values))).collect())
                .await;
            Ok(findings)
        })
    }
}

/// What the error by `noise` is taken from, in words.
const fn basis(noise: &Noise<'_>) -> &'static str {
    match noise {
        Noise::Same(_) => "the noise you gave",
        Noise::PerRow(_) => "the column of errors",
        Noise::FromResiduals => "the scatter of the curve about the fit",
    }
}

/// The settings, held against the axis: the band asked for, and the whole question.
fn asked(request: &RequestOwned, across: &ColumnOwned) -> StepResult<(Own, DrawnBand, Method)> {
    let own: Own = settings(&request.settings)?;
    let refuse = refuse::<Own>;
    let [band] = own.band.bands[..] else {
        let why = "Draw the one band to ask for: its place and its width.";
        return Err(refuse(("band", why.to_owned())));
    };
    same_unit::<Own>("band", &own.band.unit, across)?;
    let mut method = own.method(&band).map_err(refuse)?;
    for region in regions::<Own>("left_out", &own.left_out, across)? {
        if region.contains(band.place) {
            let why = "The band itself is in a region left out. Move one of them.";
            return Err(refuse(("left_out", why.to_owned())));
        }
        method = method.without(region).map_err(at("left_out")).map_err(refuse)?;
    }
    Ok((own, band, method))
}

/// Why the question has no answer.
fn unanswered(error: CurveError) -> JobErrorOwned {
    match error {
        CurveError::Setting { name: "the noise", .. } => {
            unfit(Place::Column(ERRORS), "An error is missing, or not more than 0. Each row with a value needs one.")
        }
        CurveError::Setting { name: "the place of the band", .. } => {
            refuse::<Own>(("band", "The band is outside the curve. Move it.".to_owned()))
        }
        CurveError::TooFew { .. } => refuse::<Own>(at("band")(error)),
        CurveError::TooMany { .. } => refuse::<Own>(at("reach")(error)),
        CurveError::Undetermined(_) => refuse::<Own>(at("baseline")(error)),
        other => refused(VALUES, other),
    }
}

/// What the answer is told with.
struct Said<'a> {
    own: &'a Own,
    band: DrawnBand,
    /// What the error by the noise was taken from.
    rests_on: &'static str,
    /// The mean distance of two rows.
    spacing: f64,
    across: &'a ColumnOwned,
    values: &'a ColumnOwned,
}

impl Said<'_> {
    fn findings(&self, found: &KnownBand) -> FindingsOwned {
        let mut findings = FindingsOwned::default();
        match found.answer {
            Answer::Stands(height) => {
                findings.bands.extend(self.stands(found, height.value, height.error));
            }
            Answer::AtMost(most) => findings.limits = self.limits(found, most),
        }
        findings.notes.push(self.answer(found));
        findings.notes.push(self.error(found));
        findings.notes.extend(self.narrow());
        findings
    }

    fn stands(&self, found: &KnownBand, height: f64, error: Option<f64>) -> Option<BandOwned> {
        let share = found.area_per_height;
        Some(BandOwned {
            across: ACROSS,
            of: VALUES,
            name: "Known band".into(),
            // place and width were given: they have no error
            place: measure(self.band.place, None)?,
            width: measure(self.band.width, None)?,
            height: measure(height, error)?,
            area: measure(height * share, error.map(|error| error * share))?,
        })
    }

    fn limits(&self, found: &KnownBand, most: f64) -> Vec<LimitOwned> {
        let place = with_unit(self.band.place, &self.across.unit);
        let limit = |what: &str, unit: String, at_most: f64| LimitOwned {
            name: cut(&format!("{what} at {place}"), NAME_MAX).to_owned(),
            unit,
            place: Place::Table(0),
            at_most,
            confidence: Ppm::new((self.own.confidence * ALL_PPM).round() as u32),
        };
        let height = limit("Height", self.values.unit.clone(), most);
        let area = limit("Area", product(&self.values.unit, &self.across.unit), most * found.area_per_height);
        [height, area].into_iter().filter(|limit| limit.at_most.is_finite()).collect()
    }

    /// Whether the band stands, in words.
    fn answer(&self, found: &KnownBand) -> NoteOwned {
        let place = with_unit(self.band.place, &self.across.unit);
        let error = found.judged().error;
        let height = format!("{} ± {}", digits(found.height), with_unit(error, &self.values.unit));
        told(match found.answer {
            Answer::Stands(_) => format!("A band stands at {place}. Its height is {height}."),
            Answer::AtMost(most) => format!(
                "No band shows at {place}. One that is there is at most {} high, with a chance of {} %. The height nearest to the curve \
                 is {height}, too little to tell it from none.",
                with_unit(most, &self.values.unit),
                digits(self.own.confidence * 100.0)
            ),
        })
    }

    /// What the error rests on.
    fn error(&self, found: &KnownBand) -> NoteOwned {
        let (noise, rests_on) = (found.by_noise.error, self.rests_on);
        let Some(beside) = found.by_surroundings else {
            let why = if self.own.places_beside.get() == 0 {
                "No places beside the band were asked.".to_owned()
            } else {
                format!(
                    "Only {} beside the band could be asked, and it takes {SURROUNDINGS_MIN}.",
                    many(found.beside.len(), "place")
                )
            };
            return doubtful(format!(
                "The error rests on {rests_on} alone. {why} A ripple or a rough baseline can pass for a band."
            ));
        };
        let places = many(found.beside.len(), "place");
        if beside.error > ROUGH_MIN * noise {
            return told(format!(
                "The same band was asked for at {places} beside this one, and the heights there scatter by {}. That is {} times what \
                 {rests_on} gives, so the curve has a ripple, a rough baseline or other bands. The error counts it. Take a ripple \
                 away and leave other bands out to get a smaller one.",
                with_unit(beside.error, &self.values.unit),
                digits((beside.error / noise * 10.0).round() / 10.0)
            ));
        }
        told(format!(
            "The error rests on {rests_on}. The same band was asked for at {places} beside this one, and the heights there scatter no \
             more than that."
        ))
    }

    fn narrow(&self) -> Option<NoteOwned> {
        (self.band.width < BAND_ROWS_MIN * self.spacing).then(|| {
            doubtful(format!(
                "The band is less than {BAND_ROWS_MIN} rows wide: a spike of one or two rows can pass for it. A second curve of the \
                 same thing shows whether it stays."
            ))
        })
    }
}
