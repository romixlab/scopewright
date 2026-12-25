//! Bands and marks as points beside the curve they were found on.

use super::sheet::Sheet;
use super::{Axes, Kind};
use crate::step::columns::{Given, column_at};
use eventfull_dataset::{Column, ColumnIndex};
use eventfull_table_api::{BandOwned, MarkAt, MarkOwned, Region};

/// A curve in the order of its places, to be read between its rows.
struct Curve(Vec<(f64, f64)>);

impl Curve {
    fn new(places: &[f64], values: &[f64]) -> Self {
        let points = places.iter().copied().zip(values.iter().copied());
        let mut points: Vec<_> = points.filter(|(place, value)| place.is_finite() && value.is_finite()).collect();
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self(points)
    }

    /// Its value at `place`, on the line between the rows beside it; `None` past its ends.
    fn at(&self, place: f64) -> Option<f64> {
        let after = self.0.partition_point(|(at, _)| *at < place);
        let (to, high) = *self.0.get(after)?;
        if to <= place {
            return Some(high);
        }
        let (from, low) = *self.0.get(after.checked_sub(1)?)?;
        Some(low + (high - low) * (place - from) / (to - from))
    }
}

/// The curve of the input `at`, with its column.
fn curve(sheet: &Sheet, at: ColumnIndex) -> Option<(Column, Curve)> {
    let (_, places) = sheet.across()?;
    let (column, values) = sheet.input(at)?;
    Some((column.clone(), Curve::new(places, values)))
}

/// Draws each of `bands` under the curve it is of: a line up to its top there, as long as its height, and one across at half
/// the height, as long as its width.
pub(super) fn bands(sheet: &mut Sheet, given: &[Given], axes: &Axes, bands: &[BandOwned]) {
    for of in &axes.values {
        let is_of = |band: &&BandOwned| column_at(given, band.across) == axes.across && column_at(given, band.of) == Some(*of);
        let mut found = bands.iter().filter(is_of).peekable();
        if found.peek().is_none() {
            continue;
        }
        let Some((column, curve)) = curve(sheet, *of) else {
            continue;
        };
        let (mut places, mut values) = (Vec::new(), Vec::new());
        for band in found {
            let (place, half) = (band.place.value, band.width.value / 2.0);
            let height = band.height.value;
            let top = curve.at(place).unwrap_or(height);
            let middle = top - height / 2.0;
            places.extend([place, place, place, place - half, place + half, place]);
            values.extend([top - height, top, f64::NAN, middle, middle, f64::NAN]);
        }
        add(sheet, Kind::Bands, &column, Vec::new(), (&places, &values));
    }
}

/// Draws `marks` on the first curve: a point at each place, and the rows of the curve inside each stretch.
pub(super) fn marks(sheet: &mut Sheet, given: &[Given], axes: &Axes, marks: &[MarkOwned]) {
    let along: Vec<_> = marks.iter().filter(|mark| column_at(given, mark.across) == axes.across).collect();
    let Some((column, curve)) = axes.values.first().filter(|_| !along.is_empty()).and_then(|at| curve(sheet, *at)) else {
        return;
    };
    let stretches = Stretches::new(along.iter().filter_map(|mark| match mark.at {
        MarkAt::Region(region) => Some(region),
        MarkAt::Point(_) | MarkAt::Unknown(_) => None,
    }));
    let inside = inside(sheet, axes, &stretches);
    // the ends of a stretch are marked too: it may lie between two rows
    let points = along.iter().flat_map(|mark| match mark.at {
        MarkAt::Point(place) => [Some(place), None],
        MarkAt::Region(region) => [Some(region.from), Some(region.to)],
        MarkAt::Unknown(_) => [None, None],
    });
    let points = points.flatten().filter_map(|place| Some((place, curve.at(place)?)));
    let (places, values): (Vec<f64>, Vec<f64>) = points.unzip();
    add(sheet, Kind::Marks, &column, inside, (&places, &values));
}

/// The cells of the first curve in the rows inside `stretches`, missing in the others.
fn inside(sheet: &Sheet, axes: &Axes, stretches: &Stretches) -> Vec<f64> {
    let values = axes.values.first().and_then(|at| sheet.input(*at));
    let (Some((_, places)), Some((_, values))) = (sheet.across(), values) else {
        return Vec::new();
    };
    let cells = places.iter().zip(values);
    cells.map(|(place, value)| if stretches.has(*place) { *value } else { f64::NAN }).collect()
}

fn add(sheet: &mut Sheet, kind: Kind, column: &Column, first: Vec<f64>, (places, values): (&[f64], &[f64])) {
    let unit = sheet.across().map(|(across, _)| across.unit.clone());
    if let Some(from) = unit.and_then(|unit| sheet.append(&unit, places)) {
        sheet.joined(kind, column, first, (from, values));
    }
}

/// Stretches of an axis in rising order that do not overlap.
struct Stretches(Vec<Region>);

impl Stretches {
    fn new(regions: impl Iterator<Item = Region>) -> Self {
        let mut all: Vec<Region> = regions.collect();
        all.sort_by(|a, b| a.from.total_cmp(&b.from));
        let mut joined: Vec<Region> = Vec::new();
        for region in all {
            match joined.last_mut() {
                Some(last) if region.from <= last.to => last.to = last.to.max(region.to),
                _ => joined.push(region),
            }
        }
        Self(joined)
    }

    fn has(&self, place: f64) -> bool {
        let after = self.0.partition_point(|region| region.from <= place);
        after.checked_sub(1).and_then(|at| self.0.get(at)).is_some_and(|region| place <= region.to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_is_read_between_its_rows_in_any_order() {
        let curve = Curve::new(&[3.0, 1.0, 2.0, f64::NAN], &[30.0, 10.0, 20.0, 5.0]);
        assert_eq!(curve.at(1.0), Some(10.0));
        assert_eq!(curve.at(2.5), Some(25.0));
        assert_eq!(curve.at(3.0), Some(30.0));
        assert_eq!((curve.at(0.9), curve.at(3.1)), (None, None));
    }

    #[test]
    fn stretches_that_overlap_are_one() {
        let regions = [(5.0, 6.0), (1.0, 3.0), (2.0, 4.0)].map(|(from, to)| Region { from, to });
        let stretches = Stretches::new(regions.into_iter());
        assert_eq!(stretches.0.len(), 2);
        let held = [0.9, 1.0, 3.5, 4.1, 5.0, 6.1].map(|place| stretches.has(place));
        assert_eq!(held, [false, true, true, false, true, false]);
    }
}
