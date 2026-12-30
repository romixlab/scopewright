//! What a fit found, in numbers and in words.

use super::FitSettingsOwned;
use crate::find::{left_out, noise as noise_of_curve};
use crate::line::{ACROSS, VALUES};
use crate::words::{digits, doubtful, figure, many, measure, told, with_unit};
use eventfull_curve::{Bound, Caution, Estimate, Fit, Fitted, FittedBand, Found, NoiseUsed, Outcome, Role};
use eventfull_step_module::api::{BandPair, FigureOwned, FindingsOwned};
use eventfull_step_module::band_pairs;
use eventfull_step_module::tables::{BandOwned, ColumnOwned, Measure, NoteLevel, NoteOwned, Place};

/// The fewest rows a band is wide where it can be told from a spike.
const BAND_ROWS_MIN: f64 = 3.0;
/// The share of the region above which a band can stand in for the baseline.
const WIDE_SHARE: f64 = 0.5;

/// What the fit started from, and the rows it was held against.
pub(super) struct Looked {
    /// What the search found; None where the bands were drawn.
    pub(super) found: Option<Found>,
    /// The mean distance of two rows.
    pub(super) spacing: f64,
    /// The length of the region of the fit.
    pub(super) length: f64,
}

/// The bands with their errors, the figures beside them, and what is to be known before they are relied on.
pub(super) fn findings(fit: &Fit, own: &FitSettingsOwned, looked: &Looked, across: &ColumnOwned, values: &ColumnOwned) -> FindingsOwned {
    // the places of figures and notes count in the bands that are given
    let given: Vec<(&FittedBand, usize, BandOwned)> =
        fit.bands.iter().zip(0..).filter_map(|(band, at)| Some((band, at, described(band, at)?))).collect();
    let mut figures: Vec<FigureOwned> = Vec::new();
    let mut notes = notes(fit, looked.found.as_ref(), values);
    for ((band, at, _), place) in given.iter().zip(0_u16..) {
        figures.extend(parts(band, Place::Band(place), across));
        notes.extend(at_bounds(band, *at, Place::Band(place), across, values));
        notes.extend(misleads(band, *at, looked, across).map(|note| NoteOwned { place: Place::Band(place), ..note }));
    }
    figures.extend(ratios(fit, own));
    figures.extend(of_fit(fit, values));
    let places: Vec<usize> = given.iter().map(|(_, at, _)| *at).collect();
    FindingsOwned {
        band_pairs: pairs(fit, &places),
        bands: given.into_iter().map(|(_, _, band)| band).collect(),
        figures,
        notes,
        ..FindingsOwned::default()
    }
}

/// How the errors of every two of the bands that are given go together; `given` are their places in the fit.
fn pairs(fit: &Fit, given: &[usize]) -> Vec<BandPair> {
    // a band that is not given gets a place past those that are, and its pairs go
    let mut past = given.len()..;
    let place = |at: usize| given.iter().position(|given| *given == at).or_else(|| past.next());
    let places: Vec<u16> = (0..fit.bands.len()).filter_map(place).filter_map(|place| u16::try_from(place).ok()).collect();
    let mut pairs = band_pairs(fit, &places);
    pairs.retain(|pair| usize::from(pair.other) < given.len());
    pairs
}

fn measured(estimate: Estimate) -> Option<Measure> {
    measure(estimate.value, estimate.error)
}

fn described(band: &FittedBand, at: usize) -> Option<BandOwned> {
    Some(BandOwned {
        across: ACROSS,
        of: VALUES,
        name: format!("Band {}", at + 1),
        place: measured(band.get(Role::Centre)?)?,
        width: measured(band.full_width).filter(|width| width.value >= 0.0)?,
        height: measured(band.get(Role::Height)?)?,
        area: measured(band.area)?,
    })
}

/// The figures a shape has beside place, width, height and area.
fn parts(band: &FittedBand, place: Place, across: &ColumnOwned) -> Vec<FigureOwned> {
    let parts = [
        (Role::LorentzShare, "Share of Lorentz", ""),
        (Role::GaussWidth, "Width of the Gauss part", across.unit.as_str()),
        (Role::LorentzWidth, "Width of the Lorentz part", across.unit.as_str()),
    ];
    let part = |(role, name, unit): (Role, &str, &str)| figure(name, unit, place, measured(band.get(role)?));
    parts.into_iter().filter_map(part).collect()
}

/// The place of the band that ratios and correlations are given over: the one asked for, else the highest. None without bands.
pub(super) fn reference(fit: &Fit, own: &FitSettingsOwned) -> Option<usize> {
    let height = |band: &FittedBand| band.get(Role::Height).map_or(0.0, |height| height.value.abs());
    let highest = || (0..fit.bands.len()).max_by(|a, b| height(&fit.bands[*a]).total_cmp(&height(&fit.bands[*b])));
    own.reference.map(|band| usize::from(band.get()) - 1).or_else(highest)
}

/// The areas and the heights of the bands, each over those of the reference.
fn ratios(fit: &Fit, own: &FitSettingsOwned) -> Vec<FigureOwned> {
    let Some(b) = reference(fit, own) else {
        return Vec::new();
    };
    let mut ratios = Vec::new();
    for a in (0..fit.bands.len()).filter(|a| *a != b) {
        for (what, ratio) in [("Area", fit.area_ratio(a, b)), ("Height", fit.height_ratio(a, b))] {
            let name = format!("{what} of band {} over band {}", a + 1, b + 1);
            ratios.extend(figure(name, "", Place::Table(0), ratio.and_then(measured)));
        }
    }
    ratios
}

/// The figures of the fit as a whole.
fn of_fit(fit: &Fit, values: &ColumnOwned) -> Vec<FigureOwned> {
    let whole = |name: &str, unit: &str, number| figure(name, unit, Place::Table(0), measure(number, None));
    let scatter = match fit.noise {
        NoiseUsed::FromResiduals(noise) => whole("Scatter about the fit", &values.unit, noise),
        // about 1 where the shapes are right and the noise given is the true one
        NoiseUsed::Given => whole("Reduced chi squared", "", fit.chi_squared_reduced),
    };
    scatter.into_iter().collect()
}

fn notes(fit: &Fit, start: Option<&Found>, values: &ColumnOwned) -> Vec<NoteOwned> {
    let rounds = many(fit.iterations, "round");
    let mut notes = vec![match fit.outcome {
        Outcome::Converged => told(format!("The fit converged after {rounds}.")),
        Outcome::RoundsRanOut => failed(format!(
            "The fit did not converge: after {rounds} it was still getting better. Its numbers are no answer, and there are no \
             errors. Allow more rounds, or start nearer to the bands."
        )),
        Outcome::Stalled => failed(format!(
            "The fit did not converge: after {rounds} no step made it better, yet it is not at its best. Its numbers are no \
             answer, and there are no errors. Start nearer to the bands, or take fewer."
        )),
    }];
    if let Some(found) = start {
        notes.push(told(format!(
            "It started from {} that the search found. {} Draw the bands to get a curve of each.",
            many(found.bands.len(), "band"),
            noise_of_curve(found, values)
        )));
        notes.extend(left_out(found));
    }
    if fit.outcome == Outcome::Converged {
        notes.push(noise(fit, values));
    }
    notes.extend(fit.cautions.iter().filter_map(caution));
    notes
}

fn failed(text: String) -> NoteOwned {
    NoteOwned { level: NoteLevel::Failed, ..told(text) }
}

/// The noise the errors rest on.
fn noise(fit: &Fit, values: &ColumnOwned) -> NoteOwned {
    match fit.noise {
        NoiseUsed::FromResiduals(noise) => told(format!(
            "The errors rest on a noise of {} in each row, taken from the scatter of the curve about the fit. It counts what the \
             shapes do not fit as noise too. If the curve was smoothed or resampled, the errors are too small.",
            with_unit(noise, &values.unit)
        )),
        NoiseUsed::Given => told(format!(
            "The errors rest on the noise you gave. The scatter of the curve about the fit is {} times as much: about 1 where the \
             noise and the shapes are right.",
            digits(fit.chi_squared_reduced.max(0.0).sqrt())
        )),
    }
}

/// A caution of the fit; None for one that another note tells with its numbers.
fn caution(caution: &Caution) -> Option<NoteOwned> {
    match caution {
        Caution::NoiseFromData | Caution::NotConverged | Caution::AtBound => None,
        other => Some(doubtful(other.to_string())),
    }
}

/// A warning where the width of a band makes it a doubtful one: narrow as a spike, or wide as the baseline.
fn misleads(band: &FittedBand, at: usize, looked: &Looked, across: &ColumnOwned) -> Option<NoteOwned> {
    let (width, number) = (band.full_width.value, at + 1);
    let wide = with_unit(width, &across.unit);
    if width < BAND_ROWS_MIN * looked.spacing {
        return Some(doubtful(format!(
            "Band {number} is {wide} wide, less than {BAND_ROWS_MIN} rows: it cannot be told from a spike. A second curve of the same \
             thing shows whether it stays."
        )));
    }
    (width > WIDE_SHARE * looked.length).then(|| {
        doubtful(format!(
            "Band {number} is {wide} wide, more than half of the {} that are fitted: it can stand in for the baseline. Fit a wider \
             region, or set a greatest width.",
            with_unit(looked.length, &across.unit)
        ))
    })
}

/// The parameters of a band that stand at a bound.
fn at_bounds(band: &FittedBand, at: usize, place: Place, across: &ColumnOwned, values: &ColumnOwned) -> Vec<NoteOwned> {
    let note = |fitted: &Fitted| {
        let end = match fitted.bound? {
            Bound::Least => "least",
            Bound::Most => "greatest",
        };
        let (what, unit) = match fitted.role {
            Role::Height => ("height", values.unit.as_str()),
            Role::Centre => ("place", across.unit.as_str()),
            Role::Width => ("width", across.unit.as_str()),
            Role::GaussWidth => ("width of the Gauss part", across.unit.as_str()),
            Role::LorentzWidth => ("width of the Lorentz part", across.unit.as_str()),
            Role::LorentzShare => ("share of Lorentz", ""),
            Role::Baseline(_) => return None,
        };
        let text = format!(
            "Band {}: its {what} stands at the {end} value allowed, {}. It has no error, and the other errors hold only for that \
             value.",
            at + 1,
            with_unit(fitted.estimate.value, unit)
        );
        Some(NoteOwned { place, ..doubtful(text) })
    };
    band.parameters.iter().filter_map(note).collect()
}
