//! The ratio of D to G, and the size of crystallites that follows from it.

use crate::input::{Bands, NANOMETRES, SHIFT, error_of, info, numbers, optional, places, shifts, with_errors};
use crate::laser::{Laser, LaserSettings};
use crate::lines::{Line, Names};
use crate::sources::CANCADO_2006;
use crate::words::{figure, measures, note, number, with_error};
use eventfull_step_module::api::{FindingsOwned, OutputOwned, PlanOwned, RequestOwned, RoleNeeded, Rows, StepInfoOwned};
use eventfull_step_module::tables::{CellsOwned, Measure, NoteLevel, NoteOwned};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, need, settings};
use shrink_wrap::prelude::*;

/// The needs of the step, by their places.
const PLACES: u16 = 0;
const HEIGHTS: Values = Values { value: 1, error: 2, correlation: 5 };
const AREAS: Values = Values { value: 3, error: 4, correlation: 6 };

/// The size of crystallites in nm is this times the fourth power of the laser in nm, over the ratio of the areas.
const GRAPHITE_FACTOR: f64 = 2.4e-10;
/// The lasers the formula was measured with, in nm.
const LASERS: [f64; 2] = [457.9, 647.0];
/// The sizes it was measured for, in nm.
const SIZES: [f64; 2] = [20.0, 490.0];
/// How far from a place that is set a band may be, in 1/cm.
const CHOSEN_REACH: f64 = 30.0;
/// A correlation from here on is that of a band with itself.
const ITSELF: f64 = 1.0 - 1e-9;

/// The needs that belong to one kind of value.
struct Values {
    value: u16,
    error: u16,
    correlation: u16,
}

/// Settings of the ratio.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Default))]
pub struct RatioSettings {
    /// About where D is, in 1/cm: the nearest band within 30 1/cm is taken. Not set: the band that "Name the bands" calls D.
    pub d: Option<f64>,
    /// About where G is, in 1/cm: the nearest band within 30 1/cm is taken. Not set: the band that "Name the bands" calls G.
    pub g: Option<f64>,
}

impl Group for RatioSettings {
    const ID: &'static str = "tech.vhrd.scopewright-raman.ratio";
    const LABEL: &'static str = "Bands of the ratio";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::ratio::RatioSettings);

    fn check(&self) -> Result<(), (&'static str, String)> {
        for (field, place) in [("d", self.d), ("g", self.g)] {
            if place.is_some_and(|place| !place.is_finite() || place <= 0.0) {
                return Err((field, format!("The place must be more than 0 {SHIFT}.")));
            }
        }
        Ok(())
    }
}

/// The step.
pub(crate) struct Ratio;

impl Step for Ratio {
    fn info(&self) -> StepInfoOwned {
        info(
            "ratio",
            "Ratio D/G",
            "Divides D by G, by height and by area, and gives the size of crystallites that the areas mean. It misleads where D' or \
             a broad band of amorphous carbon was not fitted on its own: its area is then in G or in D.",
            &[LaserSettings::ID, RatioSettings::ID],
            vec![
                places(),
                need("Height", RoleNeeded::Measured),
                optional("Height error", RoleNeeded::ErrorOf),
                need("Area", RoleNeeded::Measured),
                optional("Area error", RoleNeeded::ErrorOf),
                optional("Height correlation", RoleNeeded::Measured),
                optional("Area correlation", RoleNeeded::Measured),
            ],
        )
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        shifts(request)?;
        for values in [HEIGHTS, AREAS] {
            error_of(request, values.error, values.value)?;
        }
        Laser::of(request)?;
        let _: RatioSettings = settings(&request.settings)?;
        let mut columns = vec![numbers("D at", SHIFT), numbers("G at", SHIFT)];
        columns.extend(with_errors("D/G by height", "", 2));
        columns.extend(with_errors("D/G by area", "", 4));
        columns.extend(with_errors("Crystallite size", NANOMETRES, 6));
        let table = OutputOwned {
            name: "Ratio D/G".into(),
            rows: Rows::Own { rows: Some(1) },
            columns,
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let Laser { wavelength, mut notes } = Laser::of(&request)?;
            let own: RatioSettings = settings(&request.settings)?;
            let bands = Bands::read(&request, &mut desk).await?;
            let places = bands.of(PLACES);
            let names = Names::of(&places, &bands.of(HEIGHTS.value), wavelength, false);
            let pair = Pair {
                d: chosen(&places, own.d, names.row(Line::D)),
                g: chosen(&places, own.g, names.row(Line::G)),
            };
            notes.extend(pair.missing());
            let (height, area) = (pair.ratio(&bands, &HEIGHTS), pair.ratio(&bands, &AREAS));
            if [&height, &area].into_iter().flatten().any(|ratio| ratio.is_widest) {
                notes.push(note(
                    NoteLevel::Told,
                    "How the errors of D and G go together is not known, so an error is the greatest it can be.",
                ));
            }
            let size = match (&area, names.row(Line::Breathing)) {
                (Some(_), Some(_)) => Err(format!(
                    "No size of crystallites: a band can be an RBM, and the formula is for graphite and not for nanotubes \
                     ({CANCADO_2006})."
                )),
                (Some(_), None) if names.has_lower_g => Err(format!(
                    "No size of crystallites: a band lies just below G, as nanotubes and amorphous carbon have one, and the formula \
                     is for graphite ({CANCADO_2006})."
                )),
                (Some(area), None) => size(area.is, wavelength),
                (None, _) => Err("No size of crystallites: there is no ratio of the areas.".into()),
            };
            notes.push(told_size(&size));
            let (height, area, size) = (height.map(|ratio| ratio.is), area.map(|ratio| ratio.is), size.ok());
            let at = |row: Option<usize>| row.and_then(|row| places.get(row).copied().flatten()).unwrap_or(f64::NAN);
            let mut cells: Vec<CellsOwned> = [pair.d, pair.g].map(|row| CellsOwned::numbers(vec![at(row)])).into();
            cells.extend([height, area, size].iter().flat_map(|found| measures(&[*found])));
            desk.give(0, cells).await;
            let figures = [
                figure("D/G by height", "", height),
                figure("D/G by area", "", area),
                figure("Crystallite size", NANOMETRES, size),
            ];
            Ok(FindingsOwned {
                figures: figures.into_iter().flatten().collect(),
                notes,
                ..FindingsOwned::default()
            })
        })
    }
}

/// The band nearest to the place that is set, else the one that was `named`.
fn chosen(places: &[Option<f64>], set: Option<f64>, named: Option<usize>) -> Option<usize> {
    let Some(set) = set else { return named };
    let off = places.iter().enumerate().filter_map(|(row, place)| Some((row, (place.as_ref()? - set).abs())));
    let near = off.filter(|(_, off)| *off <= CHOSEN_REACH);
    near.min_by(|(_, a), (_, b)| a.total_cmp(b)).map(|(row, _)| row)
}

/// The rows of D and G.
struct Pair {
    d: Option<usize>,
    g: Option<usize>,
}

/// A ratio, and whether its error is only the greatest it can be.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Divided {
    is: Measure,
    is_widest: bool,
}

impl Pair {
    /// What is said where there is no ratio.
    fn missing(&self) -> Option<NoteOwned> {
        let why = match (self.d, self.g) {
            (Some(d), Some(g)) if d == g => "D and G are the same band, so there is no ratio.",
            (Some(_), Some(_)) => return None,
            (None, Some(_)) => "No band is D, so there is no ratio. That a fit has no D does not say that it is 0.",
            (Some(_), None) => "No band is G, so there is no ratio.",
            (None, None) => "No band is D and none is G, so there is no ratio.",
        };
        Some(note(NoteLevel::Doubtful, why))
    }

    /// D over G in these values. None where one of them is missing, D is below 0, or G is not above it.
    fn ratio(&self, bands: &Bands, of: &Values) -> Option<Divided> {
        let (d, g) = (self.d?, self.g?);
        if d == g {
            return None;
        }
        let values = bands.measures(of.value, of.error);
        let (upper, lower) = (values.get(d).copied().flatten()?, values.get(g).copied().flatten()?);
        divided(upper, lower, together(&bands.of(of.correlation), d, g))
    }
}

/// How the errors of the rows `a` and `b` go together. The table holds how each band goes with one of them all, so it is known
/// only where that one is `a` or `b`.
fn together(correlations: &[Option<f64>], a: usize, b: usize) -> Option<f64> {
    let (of_a, of_b) = (correlations.get(a).copied().flatten()?, correlations.get(b).copied().flatten()?);
    let other = if of_a >= ITSELF { of_b } else { of_a };
    (of_a.max(of_b) >= ITSELF && (-1.0..=1.0).contains(&other)).then_some(other)
}

/// `a` over `b`. Its error is that to first order; with no word on how the errors go together it is the greatest it can be.
fn divided(a: Measure, b: Measure, together: Option<f64>) -> Option<Divided> {
    if a.value < 0.0 || b.value <= 0.0 {
        return None;
    }
    let value = a.value / b.value;
    let error = a.error.zip(b.error).map(|(of_a, of_b)| {
        let (from_a, from_b) = (of_a / b.value, value * of_b / b.value);
        let squared = from_a * from_a + from_b * from_b - 2.0 * together.unwrap_or(-1.0) * from_a * from_b;
        squared.max(0.0).sqrt()
    });
    let is = Measure { value, error: error.filter(|error| error.is_finite()) };
    value.is_finite().then_some(Divided { is, is_widest: is.error.is_some() && together.is_none() })
}

/// The size of crystallites in nm from the ratio of the areas, or why there is none.
fn size(ratio: Measure, laser: Option<f64>) -> Result<Measure, String> {
    let Some(laser) = laser else {
        let why = "No size of crystallites: the formula needs the laser. The table does not say its wavelength, and it is not set.";
        return Err(why.into());
    };
    if !(LASERS[0]..=LASERS[1]).contains(&laser) {
        return Err(format!(
            "No size of crystallites: the formula was measured with lasers of {} to {} nm, and this one has {} nm ({CANCADO_2006}).",
            LASERS[0],
            LASERS[1],
            number(laser, 3)
        ));
    }
    let squared = laser * laser;
    let size = GRAPHITE_FACTOR * squared * squared / ratio.value;
    if !(SIZES[0]..=SIZES[1]).contains(&size) {
        let side = if size < SIZES[0] {
            "less than the smallest"
        } else {
            "more than the largest"
        };
        return Err(format!(
            "No size of crystallites: the formula gives {side} it was measured for, {} to {} nm ({CANCADO_2006}).",
            SIZES[0], SIZES[1]
        ));
    }
    Ok(Measure {
        value: size,
        error: ratio.error.map(|error| size * error / ratio.value),
    })
}

fn told_size(size: &Result<Measure, String>) -> NoteOwned {
    match size {
        Ok(size) => note(
            NoteLevel::Told,
            format!(
                "Crystallites of {}: 2.4e-10 times the fourth power of the laser in nm, over D/G by area ({CANCADO_2006}). It holds for \
                 graphite with crystallites of {} to {} nm. The error is that of the ratio alone.",
                with_error(*size, NANOMETRES, 1),
                SIZES[0],
                SIZES[1]
            ),
        ),
        Err(why) => note(NoteLevel::Doubtful, why.as_str()),
    }
}

#[cfg(test)]
mod tests {
    use super::{divided, size, together};
    use eventfull_step_module::tables::Measure;

    const fn measure(value: f64, error: f64) -> Measure {
        Measure { value, error: Some(error) }
    }

    /// The relative errors are 0.03 and 0.04.
    #[test]
    fn the_error_of_a_ratio_minds_how_the_errors_go_together() {
        let error = |together| {
            divided(measure(200.0, 6.0), measure(100.0, 4.0), together)
                .expect("a ratio")
                .is
                .error
                .expect("an error")
        };
        assert!((error(Some(0.0)) - 2.0 * 0.05).abs() < 1e-12);
        assert!((error(Some(1.0)) - 2.0 * 0.01).abs() < 1e-9);
        assert!((error(None) - 2.0 * 0.07).abs() < 1e-12, "the greatest it can be");
    }

    #[test]
    fn a_ratio_needs_a_band_to_divide_by() {
        assert_eq!(divided(measure(1.0, 0.1), measure(0.0, 0.1), None), None);
        assert_eq!(divided(measure(-1.0, 0.1), measure(2.0, 0.1), None), None);
        let without = divided(Measure { value: 1.0, error: None }, measure(2.0, 0.1), None).expect("a ratio");
        assert_eq!((without.is.value, without.is.error, without.is_widest), (0.5, None, false));
    }

    #[test]
    fn a_correlation_counts_where_one_of_the_two_is_the_reference() {
        let correlations = [Some(1.0), Some(-0.2), Some(0.3), None];
        assert_eq!(together(&correlations, 0, 1), Some(-0.2));
        assert_eq!(together(&correlations, 2, 0), Some(0.3));
        assert_eq!(together(&correlations, 1, 2), None);
        assert_eq!(together(&correlations, 0, 3), None);
        assert_eq!(together(&[], 0, 1), None);
    }

    /// 500 nm to the fourth power is 6.25e10, times 2.4e-10 is 15.
    #[test]
    fn the_size_follows_the_laser_and_stays_in_its_range() {
        let made = size(measure(0.5, 0.05), Some(500.0)).expect("a size");
        assert!((made.value - 30.0).abs() < 1e-9);
        assert!((made.error.expect("an error") - 3.0).abs() < 1e-9);
        let green = Some(500.0);
        for (ratio, laser) in [
            (0.5, None),
            (0.5, Some(785.0)),
            (0.5, Some(325.0)),
            (1.0, green),
            (0.01, green),
            (0.0, green),
        ] {
            assert!(size(measure(ratio, 0.0), laser).is_err(), "{ratio} at {laser:?}");
        }
    }
}
