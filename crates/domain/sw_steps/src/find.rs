//! Finds the bands of a curve.

use crate::line::{ACROSS, Field, Line, VALUES, at, columns, curve_in, refuse, through};
use crate::words::{digits, doubtful, many, measure, told, with_unit};
use eventfull_curve::{FindSettings as Method, Found, FoundBand, find_bands_in_turns};
use eventfull_step_module::api::{FindingsOwned, PlanOwned, RequestOwned, StepInfoOwned};
use eventfull_step_module::tables::{BandOwned, ColumnOwned, NoteOwned};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings};
use exact_units::units::{Item, Row};
use exact_units::{Count, Range};
use shrink_wrap::prelude::*;

/// The area of a Gauss band over its height times its width.
const GAUSS_AREA: f64 = 1.064_467_019_431_226_2;
/// That of a Lorentz band, whose feet reach farther.
const LORENTZ_AREA: f64 = core::f64::consts::FRAC_PI_2;

/// Settings of the search for bands. A fit that finds its bands by itself searches with them too.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq))]
pub struct FindSettings {
    /// The rows the curve is smoothed over for the search, an odd number, about as many as the narrowest band has at half its
    /// height. The curve itself stays as it is.
    pub window: Count<Row, u16, Range<5, 1001>>,
    /// How far a band must stand out of its surroundings, in times of the noise left after smoothing, more than 0. Data that
    /// was smoothed before has less noise than it seems: set a least height for it.
    pub threshold: f64,
    /// How far a band must stand out in any case, 0 or more, in the unit of the values.
    pub height_least: f64,
    /// The narrowest band to give, at half its height, 0 or more, in the unit of the axis across.
    pub width_least: f64,
    /// The widest band to give, more than the narrowest, in the unit of the axis across. Not set: any width.
    pub width_most: Option<f64>,
    /// Also finds bands without a top of their own, by the bend they leave on the side of another. Noise can look like one.
    pub shoulders: bool,
    /// The most bands to give, those that stand out most first.
    pub bands_max: Count<Item, u8, Range<1, 64>>,
}

impl Default for FindSettings {
    fn default() -> Self {
        Self {
            window: Count::<_, u16, _>::bounded(7),
            threshold: 5.0,
            height_least: 0.0,
            width_least: 0.0,
            width_most: None,
            shoulders: false,
            bands_max: Count::<_, u8, _>::bounded(32),
        }
    }
}

impl Group for FindSettings {
    const ID: &'static str = "tech.vhrd.scopewright-steps.find";
    const LABEL: &'static str = "Search for bands";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::find::FindSettings);

    fn check(&self) -> Result<(), Field> {
        self.method().map(drop)
    }
}

impl FindSettings {
    /// The search as the curve crate takes it.
    pub(crate) fn method(&self) -> Result<Method, Field> {
        let method = Method::new(usize::from(self.window.get())).map_err(at("window"))?;
        let method = method.threshold(self.threshold).map_err(at("threshold"))?;
        let method = method.prominence(self.height_least).map_err(at("height_least"))?;
        // the least alone first, so that an error names the right field
        let method = method.widths(self.width_least, f64::INFINITY).map_err(at("width_least"))?;
        let method = match self.width_most {
            Some(most) => method.widths(self.width_least, most).map_err(at("width_most"))?,
            None => method,
        };
        let method = method.bands_max(usize::from(self.bands_max.get())).map_err(at("bands_max"))?;
        Ok(method.shoulders(self.shoulders))
    }
}

/// The step.
pub(crate) struct Find;

impl Step for Find {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "find".into(),
            label: "Find bands".into(),
            about: "Lists the bands that stand out of the noise, with place, height and width. It misleads where bands overlap: two \
                    can show as one, and widths come out too large. A fit tells them apart."
                .into(),
            menu: "Bands".into(),
            settings: vec![FindSettings::ID.into()],
            inputs: vec![curve_in()],
            drawn: vec![],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        columns(request)?;
        settings::<FindSettings>(&request.settings)?;
        // bands are findings: the curve stays as it is, and no table comes out
        Ok(PlanOwned { tables: vec![], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let (_, values) = columns(&request)?;
            let own: FindSettings = settings(&request.settings)?;
            let method = own.method().map_err(refuse::<FindSettings>)?;
            let line = Line::read(&mut desk).await?;
            let found = through(&mut desk, find_bands_in_turns(&line.curve()?, &method)).await?;
            Ok(FindingsOwned {
                bands: bands(&found),
                notes: notes(&own, &found, &values),
                ..FindingsOwned::default()
            })
        })
    }
}

fn bands(found: &Found) -> Vec<BandOwned> {
    let band = |(at, band): (usize, &FoundBand)| {
        let of_square = band.height * band.width;
        let (middle, off) = (f64::midpoint(GAUSS_AREA, LORENTZ_AREA), (LORENTZ_AREA - GAUSS_AREA) / 2.0);
        Some(BandOwned {
            across: ACROSS,
            of: VALUES,
            name: format!("Band {}{}", at + 1, if band.shoulder { ", shoulder" } else { "" }),
            place: measure(band.centre, None)?,
            width: measure(band.width, None).filter(|width| width.value >= 0.0)?,
            height: measure(band.height, None)?,
            area: measure(middle * of_square, Some((off * of_square).abs()))?,
        })
    };
    found.bands.iter().enumerate().filter_map(band).collect()
}

fn notes(own: &FindSettings, found: &Found, values: &ColumnOwned) -> Vec<NoteOwned> {
    let noise = noise(found, values);
    if found.bands.is_empty() {
        let height = digits(own.threshold);
        return vec![told(format!(
            "No band was found: nothing stands out by {height} times the smoothed noise. {noise}"
        ))];
    }
    let mut notes = vec![
        told(format!("{} found. {noise}", many(found.bands.len(), "band"))),
        told(
            "The areas are estimates: between that of a Gauss and that of a Lorentz band of this height and width. A fit gives real ones.",
        ),
    ];
    notes.extend(left_out(found));
    if found.bands.iter().any(|band| band.shoulder) {
        notes.push(doubtful(
            "The place, height and width of a shoulder are estimates from the bend of the curve. Look at each before you rely on it.",
        ));
    }
    notes
}

/// The noise of the curve, in words.
pub(crate) fn noise(found: &Found, values: &ColumnOwned) -> String {
    format!(
        "The noise of the curve is {}, from the scatter of neighbouring rows. Data that was smoothed before has more than that.",
        with_unit(found.noise, &values.unit)
    )
}

/// How many bands were over the number to give, where there were any.
pub(crate) fn left_out(found: &Found) -> Option<NoteOwned> {
    let more = many(found.left_out, "band");
    (found.left_out > 0)
        .then(|| doubtful(format!("{more} more passed the search and were left out: raise the number of bands to get them.")))
}
