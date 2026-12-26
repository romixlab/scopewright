//! A grid of the Data page: cells along axes, read into buffers the caller gives.

use crate::ProjectError;
use crate::data::value_at;
use core::ops::Range;
use eventfull_dataset::{CELLS_MAX, CellBox, Condition, GridSource, OpenDataset, Parts, PlaceIndex, ReadPart, StoredCells};
use eventfull_store::Store;

/// Most cells one read of a grid gives.
pub const GRID_READ_MAX: u64 = 1 << 30;

/// A grid open to read: the same axes for each of its quantities.
pub struct Grid {
    sources: Vec<StoredCells>,
    /// How many cells it has.
    cells: usize,
}

/// An axis of a [Grid].
#[derive(Clone, Debug, PartialEq)]
pub struct GridAxis {
    /// Its name.
    pub name: String,
    /// The symbol of the unit of its places; empty for none.
    pub unit: String,
    /// Where its cells lie, rising or falling.
    pub places: Vec<f64>,
}

/// What the cells of a [Grid] say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridQuantity {
    /// Its name.
    pub name: String,
    /// The symbol of its unit; empty for none.
    pub unit: String,
    /// Whether a cell is a complex number, its real and imaginary part read apart.
    pub is_complex: bool,
}

impl core::fmt::Debug for Grid {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Grid")
            .field("cells", &self.cells)
            .field("quantities", &self.quantities())
            .finish_non_exhaustive()
    }
}

impl Grid {
    pub(crate) fn open(store: &Store, path: &str) -> Result<Self, ProjectError> {
        value_at(store, path)?;
        let OpenDataset::Grid(sources) = eventfull_dataset::open(store, path)? else {
            return Err(ProjectError::Refused(format!("{path:?} is a table, no grid")));
        };
        let axes = sources.first().map(GridSource::axes);
        let axes = axes.ok_or_else(|| ProjectError::Damaged(format!("the grid {path:?} says nothing of its cells")))?;
        let asked = axes.iter().fold(1_u64, |cells, axis| cells.saturating_mul(axis.count().into()));
        let cells = usize::try_from(asked).ok().filter(|_| asked <= GRID_READ_MAX);
        let cells = cells.ok_or(ProjectError::TooMuch { what: "cells of a grid", max: GRID_READ_MAX })?;
        Ok(Self { sources, cells })
    }

    /// Its axes; the last runs fastest in what [Self::read_into] writes.
    pub fn axes(&self) -> Vec<GridAxis> {
        let axes = self.sources.first().map_or(&[][..], GridSource::axes);
        let axis = |axis: &eventfull_dataset::Axis| GridAxis {
            name: axis.name().to_owned(),
            unit: axis.unit().symbol().to_owned(),
            places: (0..axis.count()).filter_map(|at| axis.at(PlaceIndex::new(at))).collect(),
        };
        axes.iter().map(axis).collect()
    }

    /// What its cells say, a quantity each.
    pub fn quantities(&self) -> Vec<GridQuantity> {
        let quantity = |source: &StoredCells| GridQuantity {
            name: source.quantity().name.clone(),
            unit: source.quantity().unit.symbol().to_owned(),
            is_complex: source.parts() == Parts::Complex,
        };
        self.sources.iter().map(quantity).collect()
    }

    /// What holds for all of it.
    pub fn conditions(&self) -> Vec<Condition> {
        self.sources.first().map(|source| source.conditions().iter().cloned().collect()).unwrap_or_default()
    }

    /// How many cells it has: the product of its axes.
    pub fn cells(&self) -> usize {
        self.cells
    }

    /// Writes the part `part` of each cell of the quantity numbered `quantity` into `cells`, NaN for a missing one.
    ///
    /// # Errors
    ///
    /// [ProjectError::Dataset] when they do not read or have no such part, [ProjectError::Refused] for a quantity it does
    /// not have, or unless there is room for [Self::cells].
    pub fn read_into(&self, quantity: usize, part: ReadPart, cells: &mut [f64]) -> Result<(), ProjectError> {
        let source = self.sources.get(quantity);
        let source = source.ok_or_else(|| ProjectError::Refused(format!("the grid has no quantity {quantity}")))?;
        if cells.len() != self.cells {
            return Err(ProjectError::Refused(format!("the grid has {} cells", self.cells)));
        }
        let mut rest = cells;
        let whole: Vec<Range<u32>> = source.axes().iter().map(|axis| 0..axis.count()).collect();
        // the last box in the list is the next to write
        let mut boxes = vec![whole];
        while let Some(next) = boxes.pop() {
            let asked = CellBox::new(next.clone());
            if asked.count() > CELLS_MAX {
                let [first, second] = halves(next);
                boxes.extend([second, first]);
                continue;
            }
            let read = source.cells(&asked, part)?;
            let wrong = || ProjectError::Damaged("a part of the grid has another number of cells than its axes".to_owned());
            let (now, later) = rest.split_at_mut_checked(read.len()).ok_or_else(wrong)?;
            now.copy_from_slice(&read);
            rest = later;
        }
        if rest.is_empty() {
            Ok(())
        } else {
            Err(ProjectError::Damaged("the grid holds fewer cells than its axes".to_owned()))
        }
    }
}

/// `whole` in two along its first axis of more than one place: every cell of the first half comes before the second.
fn halves(whole: Vec<Range<u32>>) -> [Vec<Range<u32>>; 2] {
    let (mut first, mut second) = (whole.clone(), whole);
    let long = first.iter_mut().zip(&mut second).find(|(axis, _)| axis.end.saturating_sub(axis.start) > 1);
    if let Some((before, after)) = long {
        let middle = before.start.midpoint(before.end);
        before.end = middle;
        after.start = middle;
    }
    [first, second]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_splits_where_its_cells_stay_in_order() {
        assert_eq!(halves(vec![2..3, 0..5, 0..9]), [vec![2..3, 0..2, 0..9], vec![2..3, 2..5, 0..9]]);
        assert_eq!(halves(vec![0..2, 0..5]), [vec![0..1, 0..5], vec![1..2, 0..5]]);
    }
}
