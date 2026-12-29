//! Bands and marks as points beside the curve they were found on.

use super::sheet::Sheet;
use super::{Axes, Kind, Line};
use crate::columns::{Given, column_at};
use crate::tables::TableId;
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
fn curve(sheet: &Sheet, at: (TableId, ColumnIndex)) -> Option<(Column, Curve)> {
    let (_, places) = sheet.across()?;
    let (column, values) = sheet.input(at)?;
    Some((column.clone(), Curve::new(places, values)))
}

/// Draws each of `bands` under the curve it is of: a line up to its top there, as long as its height, and one across at half
/// the height, as long as its width.
pub(super) fn bands(sheet: &mut Sheet, given: &[Given], axes: &Axes, bands: &[BandOwned]) {
    let curves = axes.lines().flat_map(|line| line.values.iter().map(move |of| (line, (line.table, *of))));
    for (line, of) in curves {
        let is_of = |band: &&BandOwned| column_at(given, band.across) == line.axis() && column_at(given, band.of) == Some(of);
        let mut found = bands.iter().filter(is_of).peekable();
        if found.peek().is_none() {
            continue;
        }
        let Some((column, curve)) = curve(sheet, of) else {
            continue;
        };
        let (mut places, mut values) = (Vec::new(), Vec::new());
        for band in found {
            let (place, half) = (band.place.value * line.factor, band.width.value * line.factor / 2.0);
            let height = band.height.value;
            let top = curve.at(place).unwrap_or(height);
            let middle = top - height / 2.0;
            places.extend([place, place, place, place - half, place + half, place]);
            values.extend([top - height, top, f64::NAN, middle, middle, f64::NAN]);
        }
        add(sheet, Kind::Bands, &column, Vec::new(), (&places, &values));
    }
}

/// Draws `marks` on the first curve of the table they are along: a point at each place, and the rows of the curve inside each
/// stretch.
pub(super) fn marks(sheet: &mut Sheet, given: &[Given], axes: &Axes, marks: &[MarkOwned]) {
    for line in axes.lines() {
        let along = marks.iter().filter(|mark| column_at(given, mark.across) == line.axis());
        let along: Vec<_> = along.filter_map(|mark| in_plot(mark.at, line.factor)).collect();
        marks_of(sheet, line, &along);
    }
}

/// `at` in the unit of the plot's axis, `factor` times its own; `None` for a kind this version does not know.
fn in_plot(at: MarkAt, factor: f64) -> Option<MarkAt> {
    match at {
        MarkAt::Point(place) => Some(MarkAt::Point(place * factor)),
        MarkAt::Region(Region { from, to }) => Some(MarkAt::Region(Region { from: from * factor, to: to * factor })),
        MarkAt::Unknown(_) => None,
    }
}

/// Draws the marks `along` a line on its first curve.
fn marks_of(sheet: &mut Sheet, line: &Line, along: &[MarkAt]) {
    let of = line.values.first().filter(|_| !along.is_empty()).map(|at| (line.table, *at));
    let Some((of, (column, curve))) = of.and_then(|of| Some((of, curve(sheet, of)?))) else {
        return;
    };
    let stretches = Stretches::new(along.iter().filter_map(|at| match at {
        MarkAt::Region(region) => Some(*region),
        MarkAt::Point(_) | MarkAt::Unknown(_) => None,
    }));
    let inside = inside(sheet, of, &stretches);
    // the ends of a stretch are marked too: it may lie between two rows
    let points = along.iter().flat_map(|at| match at {
        MarkAt::Point(place) => [Some(*place), None],
        MarkAt::Region(region) => [Some(region.from), Some(region.to)],
        MarkAt::Unknown(_) => [None, None],
    });
    let points = points.flatten().filter_map(|place| Some((place, curve.at(place)?)));
    let (places, values): (Vec<f64>, Vec<f64>) = points.unzip();
    add(sheet, Kind::Marks, &column, inside, (&places, &values));
}

/// The cells of the curve `of` in the rows inside `stretches`, missing in the others.
fn inside(sheet: &Sheet, of: (TableId, ColumnIndex), stretches: &Stretches) -> Vec<f64> {
    let (Some((_, places)), Some((_, values))) = (sheet.across(), sheet.input(of)) else {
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
