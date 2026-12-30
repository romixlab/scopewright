//! The bytes that the cells of the grids being filled in one project take in memory, all together.

use super::{WriterId, refused};
use crate::files::locked;
use std::sync::{Arc, Mutex};
use sw_data_api::{DataError, TableError};
use ww_si::Bytes;

/// Most bytes of cells that all grids being filled in one project hold: those of eight grids of the most cells.
pub const GRID_BYTES_HELD_MAX: Bytes<u64> = Bytes::new(256 << 20);

/// What the grids of one project hold, and how much they may.
#[derive(Debug)]
pub(super) struct GridRoom {
    max: Bytes<u64>,
    /// One entry for each writer whose grids hold something.
    held: Mutex<Vec<(WriterId, Bytes<u64>)>>,
}

impl GridRoom {
    pub(super) fn new(max: Bytes<u64>) -> Self {
        Self { max, held: Mutex::default() }
    }

    /// Takes `more` for `by`, or says who has to finish what.
    fn take(&self, by: WriterId, more: Bytes<u64>) -> Result<(), DataError> {
        let mut held = locked(&self.held);
        let all = held.iter().fold(Bytes::new(0), |all: Bytes<u64>, (_, bytes)| all.saturating_add(*bytes));
        if all.saturating_add(more) > self.max {
            let own = held.iter().find(|(writer, _)| *writer == by).map_or(Bytes::new(0), |(_, bytes)| *bytes);
            let most_by = held.iter().max_by_key(|(_, bytes)| bytes.get()).map_or(by.actor, |(writer, _)| writer.actor);
            return Err(refused(TableError::GridsFull { max: self.max, own, most_by }));
        }
        match held.iter_mut().find(|(writer, _)| *writer == by) {
            Some((_, bytes)) => *bytes = bytes.saturating_add(more),
            None => held.push((by, more)),
        }
        Ok(())
    }

    fn give_back(&self, by: WriterId, bytes: Bytes<u64>) {
        let mut held = locked(&self.held);
        if let Some((_, has)) = held.iter_mut().find(|(writer, _)| *writer == by) {
            *has = has.saturating_sub(bytes);
        }
        held.retain(|(_, has)| *has > Bytes::new(0));
    }
}

/// What one grid holds of the room of its project; given back as it is dropped.
#[derive(Debug)]
pub(super) struct Charge {
    room: Arc<GridRoom>,
    by: WriterId,
    bytes: Bytes<u64>,
}

impl Charge {
    /// Nothing yet, for a grid that `by` fills.
    pub(super) fn new(room: &Arc<GridRoom>, by: WriterId) -> Self {
        Self { room: Arc::clone(room), by, bytes: Bytes::new(0) }
    }

    /// Takes `more`; nothing is taken when there is no room for all of it.
    pub(super) fn add(&mut self, more: Bytes<u64>) -> Result<(), DataError> {
        self.room.take(self.by, more)?;
        self.bytes = self.bytes.saturating_add(more);
        Ok(())
    }
}

impl Drop for Charge {
    fn drop(&mut self) {
        self.room.give_back(self.by, self.bytes);
    }
}
