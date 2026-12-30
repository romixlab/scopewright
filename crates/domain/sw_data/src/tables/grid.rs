//! A grid that takes its cells in order, from many calls.
//!
//! A project stores a grid in tiles, which cut across the order of the calls. So its cells wait in memory, and the grid is
//! listed once it is finished.

use super::held::Charge;
use super::{Maker, data_error, refused};
use crate::seen::{Lying, Mark};
use core::ops::Range;
use eventfull_dataset::{Axis, CellBox, Conditions, DatasetError, NewGrid, Parts, Quantity, write_grid};
use eventfull_store::Store;
use sw_api_types::LimitError;
use sw_data_api::{DataError, TableError};
use ww_si::{Bytes, Index};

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
    /// What its cells take of the room of its project; `None` for one that nothing counts.
    charge: Option<Charge>,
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
        Ok(Self { new, cells: Vec::new(), of, seen: None, charge: None })
    }

    /// The same, its cells counted by `charge`.
    pub(super) fn counted(self, charge: Charge) -> Self {
        Self { charge: Some(charge), ..self }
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
        if let Some(charge) = &mut self.charge {
            charge.add(Bytes::new(cells.len() as u64 * size_of::<f64>() as u64))?;
        }
        self.cells.extend(cells.iter().map(|cell| cell.unwrap_or(f64::NAN)));
        Ok(())
    }

    /// Writes it at its path. Refused while cells are left out.
    pub(super) fn finish(&self, store: &Store) -> Result<(), DataError> {
        self.check_full()?;
        self.write(store, || ())
    }

    /// Refused while cells are left out.
    pub(super) fn check_full(&self) -> Result<(), DataError> {
        if self.cells.len() < self.of {
            return Err(refused(TableError::NotNext { now: Index::new(self.len()) }));
        }
        Ok(())
    }

    /// Writes it, and calls `on_box` as each box of its cells is asked for. It looks at its path before the first cells, and
    /// again before the last: writing a large one takes a while.
    fn write(&self, store: &Store, mut on_box: impl FnMut()) -> Result<(), DataError> {
        let counts: Vec<u32> = self.new.axes.iter().map(Axis::count).collect();
        write_grid_held(store, self.new.clone(), self.seen, |_, asked| {
            on_box();
            self.of_box(&counts, asked)
        })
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

/// Writes the grid `new` as [write_grid] does, for the place of what was `seen` alone: it looks before the first cells, and again
/// once it has the last.
///
/// # Errors
///
/// [PathError::Changed](sw_data_api::PathError::Changed) where something else lies there, and what [write_grid] refuses.
pub fn write_grid_held(
    store: &Store,
    new: NewGrid,
    seen: Option<Mark>,
    mut read: impl FnMut(usize, &CellBox) -> Result<Vec<f64>, DatasetError>,
) -> Result<(), DataError> {
    let path = new.path.clone();
    let look = || Lying::check_now(store, &path, seen);
    look()?;
    let of_one = CellBox::all(&new.axes).count().get();
    let mut left = of_one.saturating_mul(new.quantities.len() as u64);
    let mut changed = None;
    let written = write_grid(store, new, |quantity, asked| {
        let cells = read(quantity, asked)?;
        left = left.saturating_sub(asked.count().get());
        if left == 0
            && let Err(why) = look()
        {
            changed = Some(why);
            return Err(DatasetError::Damaged("something else lies at the path".to_owned()));
        }
        Ok(cells)
    });
    written.map(|_entry| ()).map_err(|error| changed.unwrap_or_else(|| data_error(&error)))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::HeldGrid;
    use crate::seen::Lying;
    use crate::tables::Maker;
    use eventfull_core::{Actor, ActorId, ProducerOwned, RunRecordOwned};
    use eventfull_dataset::{Axis, Conditions, Quantity, Unit};
    use eventfull_store::{Store, StoreOptions};
    use sw_data_api::{DataError, PathError};
    use ww_version::{FullVersionOwned, VersionOwned};

    const PATH: &str = "data/map";
    /// More cells than one box has, 2^16.
    const SIDE: u32 = 400;

    fn full(replace: bool) -> HeldGrid {
        let axis = |name: &str| Axis::regular(name, "", 0.0, 1.0, SIDE).expect("an axis");
        let record = RunRecordOwned {
            producer: ProducerOwned {
                id: "test".into(),
                version: FullVersionOwned::new("sw_data".into(), VersionOwned::new(0, 1, 0)),
                git_sha: String::new(),
            },
            settings: None,
            inputs: Vec::new(),
            covers: None,
            covers_parts: Vec::new(),
            application: None,
            aliases: Vec::new(),
        };
        let maker = Maker { by: Actor { id: ActorId(0), session: 0 }, record };
        let quantity = Quantity { name: "q".to_owned(), unit: Unit::none() };
        let said = (Conditions::default(), String::new());
        let mut grid = HeldGrid::new(PATH.to_owned(), vec![axis("x"), axis("y")], quantity, said, replace, maker).expect("a grid");
        grid.append(&vec![Some(1.0); (SIDE * SIDE) as usize]).expect("all its cells");
        grid
    }

    /// What is made at its path while its cells are written stays there.
    #[test]
    fn a_grid_takes_the_place_of_what_was_seen_until_its_last_cells() {
        let dir = tempfile::tempdir().expect("scratch");
        let store = Store::open(&dir.path().join("p.wwt"), StoreOptions::deterministic()).expect("a project");
        full(false).finish(&store).expect("the first");
        let mark = || Lying::at(&store, &[PATH]).mark;
        let (first, mut theirs) = (mark(), None);
        let written = full(true).held_to(Some(first)).write(&store, || {
            if theirs.is_none() {
                full(true).finish(&store).expect("another's");
                theirs = Some(mark());
            }
        });
        assert_eq!(written, Err(DataError::Path { why: PathError::Changed }));
        assert_eq!(theirs, Some(mark()), "the other's stays");
        full(true).held_to(theirs).finish(&store).expect("held to what is there now");
        assert_ne!(theirs, Some(mark()));
    }
}
