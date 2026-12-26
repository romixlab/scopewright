//! The bands a fit starts from: those that were drawn, or those a search finds.

use super::{BandShape, FitSettingsOwned as Own, SEARCH_SHARE, shape_of};
use crate::find::FindSettings;
use crate::line::{VALUES, refuse, refused, turns};
use crate::words::digits;
use eventfull_curve::{Band, Curve, Found, Parameter, Region, Shape, cut, find_bands_in_turns};
use eventfull_step_module::api::RequestOwned;
use eventfull_step_module::tables::Place;
use eventfull_step_module::{Desk, Result, settings, unfit};

/// The share of the greatest height that a band starts with where the curve gives it none.
const HEIGHT_LEAST_SHARE: f64 = 0.01;

/// The start of a fit.
pub(super) struct Started {
    pub(super) bands: Vec<Band>,
    /// What the search found; None where the bands were drawn.
    pub(super) found: Option<Found>,
    /// The mean distance of two rows with a value.
    pub(super) spacing: f64,
    /// From the first such row to the last.
    pub(super) length: f64,
}

/// A band as a look at the curve gives it.
struct Seen {
    height: f64,
    centre: f64,
    width: f64,
}

/// The bands to start from.
pub(super) async fn bands(
    desk: &mut Desk,
    request: &RequestOwned,
    own: &Own,
    curve: &Curve<'_>,
    within: Option<Region>,
) -> Result<Started> {
    let span = Span::of(curve, within)?;
    let widths = span.widths(own)?;
    let [first, last] = span.ends;
    let (spacing, length) = (span.spacing, last - first);
    if !own.start.bands.is_empty() {
        let bands = own.start.bands.iter().zip(1_usize..).map(|(band, number)| {
            span.holds(number, band.place)?;
            let height = band.height.unwrap_or_else(|| span.height(curve, band.place, own.baseline.is_some()));
            span.band(own, widths, &Seen { height, centre: band.place, width: band.width })
        });
        return Ok(Started {
            bands: bands.collect::<Result<_>>()?,
            found: None,
            spacing,
            length,
        });
    }
    let found = searched(desk, request, curve, span.region).await?;
    let seen = found.bands.iter().map(|band| Seen { height: band.height, centre: band.centre, width: band.width });
    Ok(Started {
        bands: seen.map(|seen| span.band(own, widths, &seen)).collect::<Result<_>>()?,
        found: Some(found),
        spacing,
        length,
    })
}

/// The bands that the search finds in `region`, one at least.
async fn searched(desk: &mut Desk, request: &RequestOwned, curve: &Curve<'_>, region: Region) -> Result<Found> {
    let search: FindSettings = settings(&request.settings)?;
    let method = search.method().map_err(refuse::<FindSettings>)?;
    let part = cut(curve, region).map_err(|error| refused(VALUES, error))?;
    let part = Curve::new(&part.x, &part.y).map_err(|error| refused(VALUES, error))?;
    let run = find_bands_in_turns(&part, &method);
    let found = turns(desk, run, [0.0, SEARCH_SHARE]).await.map_err(|error| refused(VALUES, error))?;
    if found.bands.is_empty() {
        let why = format!(
            "No band was found to start from: nothing stands out by {} times the smoothed noise. Draw the bands, or lower the \
             threshold of the search.",
            digits(search.threshold)
        );
        return Err(unfit(Place::Column(VALUES), why));
    }
    Ok(found)
}

/// The points of the fit: where they lie, and how high.
struct Span {
    region: Region,
    /// The first and the last place with a value.
    ends: [f64; 2],
    /// The mean distance of two such places.
    spacing: f64,
    least: f64,
    most: f64,
}

impl Span {
    fn of(curve: &Curve<'_>, within: Option<Region>) -> Result<Self> {
        let present = || curve.present().filter(move |(_, x, _)| within.is_none_or(|region| region.contains(*x)));
        let ends = present().next().zip(present().last());
        let ends = ends.filter(|((_, first, _), (_, last, _))| last > first);
        let ((_, first, _), (_, last, _)) = ends.ok_or_else(|| unfit(Place::Column(VALUES), "There are fewer than two values to fit."))?;
        Ok(Self {
            region: Region::new(first, last).map_err(|error| refused(VALUES, error))?,
            ends: [first, last],
            spacing: (last - first) / present().skip(1).count() as f64,
            least: present().map(|(_, _, y)| y).fold(f64::INFINITY, f64::min),
            most: present().map(|(_, _, y)| y).fold(f64::NEG_INFINITY, f64::max),
        })
    }

    /// Refuses the drawn band of this `number` that is not between two rows with a value.
    fn holds(&self, number: usize, place: f64) -> Result<()> {
        let [first, last] = self.ends;
        if (first..=last).contains(&place) {
            return Ok(());
        }
        let why = format!(
            "Band {number} is outside the rows with a value, which run from {} to {} here. Move it or take it out.",
            digits(first),
            digits(last)
        );
        Err(refuse::<Own>(("start", why)))
    }

    /// How high the curve is at `place`: above its least value where a baseline is fitted too, else above 0.
    fn height(&self, curve: &Curve<'_>, place: f64, has_baseline: bool) -> f64 {
        let nearest = curve.present().min_by(|(_, a, _), (_, b, _)| (a - place).abs().total_cmp(&(b - place).abs()));
        let top = nearest.map_or(self.most, |(_, _, y)| y);
        if has_baseline { top - self.least } else { top }
    }

    /// `seen` where a fit can start from it. A band of no height has no slope along its place and width: it gets a low one.
    fn height_from(&self, seen: f64, falls: bool) -> f64 {
        if seen > 0.0 || falls && seen < 0.0 {
            return seen;
        }
        let greatest = self.most.abs().max(self.least.abs());
        if greatest > 0.0 { greatest * HEIGHT_LEAST_SHARE } else { 1.0 }
    }

    /// The bounds of a width: those of the settings, and where they have none a row and twice the region.
    ///
    /// The Gauss part of a Voigt band may go, as its Lorentz part may: its least width is a hundredth of a row.
    fn widths(&self, own: &Own) -> Result<[f64; 2]> {
        let [first, last] = self.ends;
        let (shortest, name) = match own.shape {
            BandShape::Voigt => (self.spacing / 100.0, "a hundredth of a row"),
            _ => (self.spacing, "one row"),
        };
        let longest = 2.0 * (last - first);
        let widths = [own.width_least.unwrap_or(shortest), own.width_most.unwrap_or(longest)];
        let [least, most] = widths;
        if most > least {
            return Ok(widths);
        }
        let field = if own.width_least.is_some() { "width_least" } else { "width_most" };
        let why = format!(
            "The width must lie between {} and {} here: {name} and twice the region.",
            digits(shortest),
            digits(longest)
        );
        Err(refuse::<Own>((field, why)))
    }

    /// From where to where a band at `centre` may move by `way`, within the rows with a value.
    fn reach(&self, centre: f64, way: f64) -> Result<[f64; 2]> {
        let [first, last] = self.ends;
        let (from, to) = ((centre - way).max(first), (centre + way).min(last));
        if to > from {
            return Ok([from, to]);
        }
        let why = "The way is too short: the numbers of the axis cannot tell its two ends apart.";
        Err(refuse::<Own>(("moves_most", why.to_owned())))
    }

    /// The band `seen` as a start, with the bounds of the settings. A width outside `least` and `most` is moved to the nearest.
    fn band(&self, own: &Own, [least, most]: [f64; 2], seen: &Seen) -> Result<Band> {
        let height = Parameter::from(self.height_from(seen.height, own.falls));
        let height = if own.falls { height } else { height.between(0.0, f64::INFINITY) };
        let centre = Parameter::from(seen.centre);
        let centre = match own.moves_most {
            Some(way) => {
                let [from, to] = self.reach(seen.centre, way)?;
                centre.between(from, to)
            }
            None => centre,
        };
        let width = |start: f64| Parameter::from(start.min(most).max(least)).between(least, most);
        Ok(match shape_of(own.shape).map_err(refuse::<Own>)? {
            Shape::Lorentz => Band::lorentz(height, centre, width(seen.width)),
            Shape::Gauss => Band::gauss(height, centre, width(seen.width)),
            Shape::PseudoVoigt => Band::pseudo_voigt(height, centre, width(seen.width), 0.5),
            Shape::Voigt => {
                // both parts together are about as wide as the band
                let part = 0.6 * seen.width;
                // the Lorentz part may go: the band is a Gauss one then
                let of_lorentz = Parameter::from(part.min(most)).between(0.0, most);
                Band::voigt(height, centre, width(part), of_lorentz)
            }
        })
    }
}
