//! A grid that takes its cells in order, from many calls.
//!
//! A project stores a grid in tiles, which cut across the order of the calls. So its cells wait in memory, and the grid is
//! listed once it is finished.

use super::{Maker, data_error, refused};
use crate::seen::{Lying, Mark};
use core::ops::Range;
use eventfull_dataset::{Axis, CellBox, Conditions, DatasetError, NewGrid, Parts, Quantity, write_grid};
use eventfull_store::Store;
use sw_api_types::LimitError;
use sw_data_api::{DataError, TableError};
use ww_si::Index;

/// Most cells a grid made by calls has: 32 MiB of numbers in memory.
pub(super) const CELLS_HELD_MAX: u32 = 1 << 22;

/// A grid being filled.
pub(super) struct HeldGrid {
    new: NewGrid,
    cells: Vec<f64>,
    /// The cells it has once it is full.
    of: usize,
    /// What lay at its path as the person was asked: it takes the place of that alone.
    seen: Option<Mark>,
}

impl HeldGrid {
    pub(super) fn new(
        path: String,
        axes: Vec<Axis>,
        quantity: Quantity,
        (conditions, note): (Conditions, String),
        replace: bool,
        maker: Maker,
    ) -> Result<Self, DataError> {
        let of = CellBox::all(&axes).count().get();
        if of > u64::from(CELLS_HELD_MAX) {
            return Err(DataError::Limit { limit: LimitError::TooMany { max: CELLS_HELD_MAX } });
        }
        let of = usize::try_from(of).map_err(|_too_many| DataError::Limit { limit: LimitError::TooMany { max: CELLS_HELD_MAX } })?;
        let new = NewGrid {
            path,
            axes,
            quantities: vec![(quantity, Parts::One)],
            conditions,
            note,
            replace,
            by: maker.by,
            record: maker.record,
        };
        Ok(Self { new, cells: Vec::new(), of, seen: None })
    }

    /// The same, for the place of what was `seen` alone.
    pub(super) fn held_to(self, seen: Option<Mark>) -> Self {
        Self { seen, ..self }
    }

    /// The cells it has now.
    pub(super) fn len(&self) -> u64 {
        self.cells.len() as u64
    }

    /// Adds `cells`, `None` a missing one; a number that is none or has no end is refused. None is added when one of them is refused.
    pub(super) fn append(&mut self, cells: &[Option<f64>]) -> Result<(), DataError> {
        let cell = |at: usize| TableError::Cell { row: Index::new(0), cell: super::new::place(at) };
        if let Some(at) = cells.iter().position(|cell| cell.is_some_and(|cell| !cell.is_finite())) {
            return Err(refused(cell(at)));
        }
        let room = self.of - self.cells.len();
        if cells.len() > room {
            return Err(refused(cell(room)));
        }
        self.cells.extend(cells.iter().map(|cell| cell.unwrap_or(f64::NAN)));
        Ok(())
    }

    /// Writes it at its path. Refused while cells are left out.
    pub(super) fn finish(&self, store: &Store) -> Result<(), DataError> {
        if self.cells.len() < self.of {
            return Err(refused(TableError::NotNext { now: Index::new(self.len()) }));
        }
        Lying::check_now(store, &self.new.path, self.seen)?;
        let counts: Vec<u32> = self.new.axes.iter().map(Axis::count).collect();
        let written = write_grid(store, self.new.clone(), |_, asked| self.of_box(&counts, asked));
        written.map(|_entry| ()).map_err(|error| data_error(&error))
    }

    /// The cells of box `asked`, the last axis the fastest.
    fn of_box(&self, counts: &[u32], asked: &CellBox) -> Result<Vec<f64>, DatasetError> {
        let outside = || DatasetError::Damaged("a box outside the grid was asked for".to_owned());
        let sides: Vec<Range<usize>> = (0..counts.len())
            .map(|axis| asked.at(axis).map(|side| side.start.get() as usize..side.end.get() as usize).ok_or_else(outside))
            .collect::<Result<_, _>>()?;
        let mut starts = vec![0];
        for (axis, (side, count)) in sides.iter().zip(counts).enumerate() {
            // the last axis is taken as a whole stretch
            let places = if axis + 1 == sides.len() {
                side.start..side.start + 1
            } else {
                side.clone()
            };
            starts = starts.iter().flat_map(|start| places.clone().map(move |at| start * *count as usize + at)).collect();
        }
        let stretch = sides.last().map_or(0, ExactSizeIterator::len);
        let mut cells = Vec::with_capacity(starts.len() * stretch);
        for start in starts {
            cells.extend_from_slice(self.cells.get(start..start + stretch).ok_or_else(outside)?);
        }
        Ok(cells)
    }
}
