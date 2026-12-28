//! The curves of a chart over one list of frequencies: one pointed at is marked in every pane.

mod through;

use std::collections::BTreeMap;
use through::circles_through;
use ve_chart::{Chart, Layer, Look, Mark, Plane, Role, Series, Symbol};

/// Which layers of a chart are curves over one list of frequencies.
#[derive(Clone, Debug, PartialEq)]
pub struct Sweep {
    /// In hertz, rising.
    frequency: Vec<f64>,
    /// The number of the curve that each layer draws, by pane and layer.
    curves: BTreeMap<[usize; 2], usize>,
}

/// A curve at a frequency, marked in a pane.
pub(crate) struct SweepMark {
    /// The pane, and its layer that is the curve.
    pub(crate) at: [usize; 2],
    /// The row of it.
    pub(crate) row: usize,
    /// The ring about it.
    pub(crate) ring: Layer,
}

impl Sweep {
    /// The layers of `chart` that are one of the curves `names` over `frequency`.
    pub(crate) fn new(chart: &Chart, frequency: Vec<f64>, names: &[String]) -> Self {
        let mut curves = BTreeMap::new();
        for (pane, layers) in chart.panes.iter().map(|pane| &pane.layers).enumerate() {
            for (at, layer) in layers.iter().enumerate().filter(|(_, layer)| matches!(layer.mark, Mark::Line(_))) {
                if let Some(curve) = names.iter().position(|name| *name == layer.name) {
                    curves.insert([pane, at], curve);
                }
            }
        }
        Self { frequency, curves }
    }

    /// The curve and the frequency at `row` of layer `at` of `chart`, as one number; `None` for a layer that is no curve.
    pub(crate) fn place_of(&self, chart: &Chart, at: [usize; 2], row: usize) -> Option<usize> {
        let curve = self.curves.get(&at)?;
        let line = line_of(chart, at)?;
        if row >= line.len() {
            return None;
        }
        let row = if is_smith(chart, at[0]) {
            row
        } else {
            // a phase has rows of its own where it passes 180°
            let [x, _] = line.point(row);
            let above = self.frequency.partition_point(|frequency| *frequency < x);
            let near = [above.checked_sub(1), Some(above)].into_iter().flatten().filter(|n| *n < self.frequency.len());
            near.min_by(|a, b| (self.frequency[*a] - x).abs().total_cmp(&(self.frequency[*b] - x).abs()))?
        };
        Some(curve * self.frequency.len() + row)
    }

    /// Every curve of `chart` at the frequency of `place`, in every pane.
    pub(crate) fn marks(&self, chart: &Chart, place: usize) -> Vec<SweepMark> {
        let count = self.frequency.len();
        let Some((curve, row)) = place.checked_div(count).zip(place.checked_rem(count)) else {
            return Vec::new();
        };
        if !self.curves.values().any(|own| *own == curve) {
            // a place of the file shown before
            return Vec::new();
        }
        let mark = |at: &[usize; 2]| {
            let line = line_of(chart, *at)?;
            let row = if is_smith(chart, at[0]) {
                row
            } else {
                row_at(line, self.frequency[row])?
            };
            let point = (row < line.len())
                .then(|| line.point(row))
                .filter(|point| point.iter().all(|part| part.is_finite()))?;
            let mark = Mark::Points(Series::new(vec![point[0]], vec![point[1]]).ok()?);
            let look = Look::role(Role::Outline).size(9.0).symbol(Symbol::Ring).unnamed();
            Some(SweepMark { at: *at, row, ring: Layer::new("pointed at", mark, look).over() })
        };
        self.curves.keys().filter_map(mark).collect()
    }

    /// The circles through the point of `place` on the Smith chart of `chart`, and the pane of that; none where it has none.
    pub(crate) fn through(&self, chart: &Chart, place: usize) -> Option<(usize, Vec<Layer>)> {
        let count = self.frequency.len();
        let (curve, row) = (place.checked_div(count)?, place.checked_rem(count)?);
        let (at, _) = self.curves.iter().find(|(at, own)| **own == curve && is_smith(chart, at[0]))?;
        let line = line_of(chart, *at).filter(|line| row < line.len())?;
        let Plane::Smith(smith) = &chart.panes.get(at[0])?.plane else {
            return None;
        };
        Some((at[0], circles_through(line.point(row), smith.reference)))
    }
}

fn line_of(chart: &Chart, [pane, layer]: [usize; 2]) -> Option<&Series> {
    match &chart.panes.get(pane)?.layers.get(layer)?.mark {
        Mark::Line(line) => Some(line),
        _ => None,
    }
}

fn is_smith(chart: &Chart, pane: usize) -> bool {
    chart.panes.get(pane).is_some_and(|pane| matches!(pane.plane, Plane::Smith(_)))
}

/// The last row of `line` at `x`, where its first numbers rise.
fn row_at(line: &Series, x: f64) -> Option<usize> {
    let (mut from, mut to) = (0, line.len());
    while from < to {
        let middle = from.midpoint(to);
        if line.point(middle)[0] <= x {
            from = middle + 1;
        } else {
            to = middle;
        }
    }
    from.checked_sub(1).filter(|row| line.point(*row)[0] == x)
}
