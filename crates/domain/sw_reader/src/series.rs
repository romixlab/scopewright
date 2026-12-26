//! The samples of a series track, and the time steps of a grid, read as items: each lasts until the next, its bytes
//! are its values as stored, little-endian.

use crate::steps::{Steps, whole};
use core::ops::Range;
use eventfull_core::TrackId;
use eventfull_store::{ChainReader, EventItem, GridCells, GridIndex, GridShape, GridValue, GridValues, ProjectPieces, Refused, StoreError};
use std::sync::Arc;
use ww_si::units::Item;
use ww_si::{Count, Magnitude};
use ww_tape::samples::Scalar;
use ww_tape::{ItemsOwned, Sample, SampleShape, TrackDefOwned, TrackKindOwned};

/// Most samples read at once.
const SAMPLES_AT_ONCE_MAX: Count<Item, u64> = Count::new(4_096);
/// Most values of a grid read at once, unless one time step holds more.
const VALUES_AT_ONCE_MAX: u64 = 1 << 18;

/// The samples of one series track.
pub(crate) struct Series<'r> {
    chain: &'r ChainReader<ProjectPieces>,
    track: TrackId,
    number: u32,
    scalar: Scalar,
    /// The values of one sample, or of one cell of a grid.
    lanes: usize,
    /// The cells of a grid; `None` for plain samples.
    grid: Option<Arc<GridIndex>>,
    steps: Steps,
}

/// `$read` with `$t` the type of the numbers of `$scalar`; `$bits` for bits, which no grid holds.
macro_rules! by_scalar {
    ($scalar:expr, $t:ident => $read:expr, bits => $bits:expr) => {
        match $scalar {
            Scalar::I8 => {
                type $t = i8;
                $read
            }
            Scalar::I16 => {
                type $t = i16;
                $read
            }
            Scalar::I32 => {
                type $t = i32;
                $read
            }
            Scalar::I64 => {
                type $t = i64;
                $read
            }
            Scalar::U8 => {
                type $t = u8;
                $read
            }
            Scalar::U16 => {
                type $t = u16;
                $read
            }
            Scalar::U32 => {
                type $t = u32;
                $read
            }
            Scalar::U64 => {
                type $t = u64;
                $read
            }
            Scalar::F32 => {
                type $t = f32;
                $read
            }
            Scalar::F64 => {
                type $t = f64;
                $read
            }
            Scalar::Bool => $bits,
        }
    };
}
pub(crate) use by_scalar;

/// The bytes one value of `scalar` takes in an item.
pub(crate) fn value_bytes(scalar: Scalar) -> usize {
    match scalar {
        Scalar::I8 | Scalar::U8 | Scalar::Bool => 1,
        Scalar::I16 | Scalar::U16 => 2,
        Scalar::I32 | Scalar::U32 | Scalar::F32 => 4,
        Scalar::I64 | Scalar::U64 | Scalar::F64 => 8,
    }
}

impl<'r> Series<'r> {
    /// The samples `chain` holds of the track `def` defines.
    ///
    /// # Errors
    ///
    /// [StoreError] when the chain cannot be read, or the track holds no numbers.
    pub(crate) fn open(chain: &'r ChainReader<ProjectPieces>, track: TrackId, def: &TrackDefOwned) -> Result<Self, StoreError> {
        let number = def.number.get();
        let refused = || StoreError::Refused(Refused::WrongKind { number });
        let (TrackKindOwned::Series(series), ItemsOwned::Numbers { element, .. }) = (&def.kind, &def.items) else {
            return Err(refused());
        };
        let lanes = SampleShape::new(*element, series.channels.0).lanes().and_then(|lanes| usize::try_from(lanes).ok());
        let lanes = lanes.ok_or_else(refused)?;
        let (grid, steps) = if series.axes.is_empty() {
            let (timeline, damage) = chain.series_timeline(track)?;
            whole(&damage)?;
            (None, Steps::of_series(&timeline))
        } else {
            let index = chain.grid_index(track)?;
            let steps = Steps::of_grid(&index);
            (Some(index), steps)
        };
        Ok(Self {
            chain,
            track,
            number,
            scalar: element.scalar(),
            lanes,
            grid,
            steps,
        })
    }

    pub(crate) fn steps(&self) -> &Steps {
        &self.steps
    }

    /// What a stored number of sample `item` is worth in the unit of the track.
    pub(crate) fn scale(&self, item: u64) -> Option<Magnitude> {
        self.steps.scale(item)
    }

    /// The samples at `positions`, read some at a time.
    pub(crate) fn iter(&self, positions: Range<u64>) -> impl Iterator<Item = Result<EventItem, StoreError>> + '_ {
        Batches { series: self, positions, read: Vec::new().into_iter() }
    }

    /// How many samples are read at once.
    fn at_once(&self) -> Count<Item, u64> {
        match &self.grid {
            Some(index) => {
                let values = cells(index.shape()).saturating_mul(self.lanes).max(1);
                Count::new(VALUES_AT_ONCE_MAX.checked_div(values as u64).unwrap_or(1).max(1))
            }
            None => SAMPLES_AT_ONCE_MAX,
        }
    }

    /// The samples from `position` on, at most `count_max`: as many as are held in a row and read at once.
    fn read(&self, position: u64, count_max: Count<Item, u64>) -> Result<Vec<EventItem>, StoreError> {
        let items = self.steps.in_a_row(position, count_max.min(self.at_once()));
        let read = match &self.grid {
            Some(index) => by_scalar!(
                self.scalar,
                T => self.time_steps::<T>(index, &items, position)?,
                bits => return Err(StoreError::Refused(Refused::WrongKind { number: self.number }))
            ),
            None => by_scalar!(self.scalar, T => self.samples::<T>(&items, position)?, bits => self.samples::<bool>(&items, position)?),
        };
        Ok(read)
    }

    fn samples<T: Sample>(&self, items: &Range<u64>, position: u64) -> Result<Vec<EventItem>, StoreError> {
        let read = self.chain.samples::<T>(self.track, Some(items.clone()))?;
        whole(read.stopped.as_slice())?;
        let samples = read.runs.iter().flat_map(|run| {
            let numbered = (run.first_index..).zip(run.values.chunks_exact(self.lanes));
            numbered.map(|(item, values)| (item, values, run.suspect))
        });
        let samples = samples.filter_map(|(item, values, suspect)| self.item(position + item.checked_sub(items.start)?, values, suspect));
        Ok(samples.collect())
    }

    /// The time steps `items` of the grid `index`, each with all its cells: its writer takes whole time steps, so a
    /// cell is missing only with a block that does not read, which is an error.
    fn time_steps<T: GridValue + Default>(
        &self,
        index: &GridIndex,
        items: &Range<u64>,
        position: u64,
    ) -> Result<Vec<EventItem>, StoreError> {
        let shape = index.shape();
        let extents: Vec<u32> = shape.axes.iter().map(|axis| axis.extent.0).collect();
        let boxed: Vec<Range<u32>> = extents.iter().map(|extent| 0..*extent).collect();
        let (Some(first), Some(last)) = (index.tick_of(items.start), items.end.checked_sub(1).and_then(|last| index.tick_of(last))) else {
            return Ok(Vec::new());
        };
        let mut steps = WholeSteps {
            first: items.start,
            extents: &extents,
            lanes: self.lanes,
            step_values: cells(shape).saturating_mul(self.lanes).max(1),
            values: Vec::<T>::new(),
            suspect: Vec::new(),
        };
        let count = usize::try_from(items.end.saturating_sub(items.start)).unwrap_or(0);
        steps.values.resize(count.saturating_mul(steps.step_values), T::default());
        steps.suspect.resize(count, false);
        let visit = self
            .chain
            .grid_cells::<T>(index, first..last.saturating_add(1), &boxed, 0, |block| steps.take(block))?;
        if let Some(why) = visit.first_unread {
            return Err(why);
        }
        let read = (position..).zip(steps.values.chunks_exact(steps.step_values)).zip(&steps.suspect);
        Ok(read.filter_map(|((position, values), suspect)| self.item(position, values, *suspect)).collect())
    }

    /// The sample at `position` as an item of `values`.
    fn item<T: Sample>(&self, position: u64, values: &[T], suspect: bool) -> Option<EventItem> {
        let step = self.steps.get(position)?;
        let size = value_bytes(self.scalar);
        let mut payload = Vec::with_capacity(values.len().saturating_mul(size));
        for value in values {
            payload.extend(value.to_bits().to_le_bytes().iter().take(size));
        }
        Some(EventItem {
            ordinal: step.item,
            start: step.start,
            end: step.end,
            flags: 0,
            payload,
            suspect,
        })
    }
}

/// The cells of one time step of a grid.
fn cells(shape: &GridShape) -> usize {
    let extents = shape.axes.iter().map(|axis| usize::try_from(axis.extent.0).unwrap_or(usize::MAX));
    extents.fold(1, usize::saturating_mul)
}

/// Time steps put together from the blocks of a grid's tiles.
struct WholeSteps<'a, T> {
    /// The first time step.
    first: u64,
    extents: &'a [u32],
    lanes: usize,
    /// The values of one time step.
    step_values: usize,
    /// The values of every time step, its cells row-major, the last axis fastest.
    values: Vec<T>,
    /// Which time steps may be wrong.
    suspect: Vec<bool>,
}

impl<T: Copy> WholeSteps<'_, T> {
    /// Takes the time steps of `block` that are wanted.
    fn take(&mut self, block: &GridCells<'_, T>) {
        let GridValues::Cells(values) = block.values else { return };
        let in_tile = block.cells.iter().map(ExactSizeIterator::len).fold(1, usize::saturating_mul);
        for (item, step) in (block.first_item..).zip(values.chunks_exact(in_tile.saturating_mul(self.lanes).max(1))) {
            let at = item.checked_sub(self.first).and_then(|at| usize::try_from(at).ok());
            let Some((at, suspect)) = at.and_then(|at| Some((at, self.suspect.get_mut(at)?))) else {
                continue;
            };
            *suspect |= block.suspect;
            for (cell, from) in step.chunks_exact(self.lanes).enumerate() {
                let to = at * self.step_values + self.cell(cell, block.cells) * self.lanes;
                if let Some(to) = self.values.get_mut(to..to + self.lanes) {
                    to.copy_from_slice(from);
                }
            }
        }
    }

    /// The place in a time step of cell `cell` of the tile that holds the cells `tile` of each axis.
    fn cell(&self, cell: usize, tile: &[Range<u32>]) -> usize {
        let (mut rest, mut place, mut stride) = (cell, 0, 1);
        for (cells, extent) in tile.iter().zip(self.extents).rev() {
            let len = cells.len().max(1);
            place += (rest % len + cells.start as usize) * stride;
            rest /= len;
            stride *= *extent as usize;
        }
        place
    }
}

/// The samples of a range, read some at a time. It ends after an error.
struct Batches<'s> {
    series: &'s Series<'s>,
    /// The positions not read yet.
    positions: Range<u64>,
    read: std::vec::IntoIter<EventItem>,
}

impl Iterator for Batches<'_> {
    type Item = Result<EventItem, StoreError>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(item) = self.read.next() {
            return Some(Ok(item));
        }
        let left = self.positions.end.saturating_sub(self.positions.start);
        if left == 0 {
            return None;
        }
        match self.series.read(self.positions.start, Count::new(left)) {
            Ok(read) if !read.is_empty() => {
                self.positions.start = self.positions.start.saturating_add(read.len() as u64);
                self.read = read.into_iter();
                self.read.next().map(Ok)
            }
            Ok(_) => {
                self.positions.start = self.positions.end;
                None
            }
            Err(error) => {
                self.positions.start = self.positions.end;
                Some(Err(error))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cells_of_a_tile_have_their_place_in_the_time_step() {
        let steps = WholeSteps::<u8> {
            first: 0,
            extents: &[3, 4],
            lanes: 1,
            step_values: 12,
            values: Vec::new(),
            suspect: Vec::new(),
        };
        let tile = [1..3, 2..4];
        let places: Vec<_> = (0..4).map(|cell| steps.cell(cell, &tile)).collect();
        assert_eq!(places, [6, 7, 10, 11], "rows 1 and 2, columns 2 and 3, of 4 columns");
    }
}
