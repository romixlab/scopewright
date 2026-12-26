//! What only the run of an entry says: how much it holds, what it takes and what it was made from.

use crate::index::{Index, Known, Shape};
use eventfull_core::{RunId, TrackId};
use eventfull_dataset::stored::DatasetOwned;
use eventfull_dataset::{DatasetError, GridSource as _, OpenDataset, TableSource as _};
use eventfull_store::Store;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_api_types::DataRoot;
use sw_data_api::{EntryKindOwned, EntryStateOwned};
use ww_si::units::{Item, Row};
use ww_si::{Bytes, Count};

/// The media type of bytes nobody told apart.
const UNKNOWN_FILE: &str = "application/octet-stream";

/// The facts of one entry.
#[derive(Debug, Clone)]
pub(crate) struct Facts {
    pub(crate) kind: EntryKindOwned,
    pub(crate) state: EntryStateOwned,
    pub(crate) size: Bytes<u64>,
    /// The runs it was made from.
    pub(crate) sources: Arc<[RunId]>,
}

/// What a run that nobody writes any more came to; it never changes.
#[derive(Debug, Clone)]
struct Closed {
    holds: Holds,
    size: Bytes<u64>,
    sources: Arc<[RunId]>,
}

/// How much a run holds.
#[derive(Debug, Clone, Copy)]
enum Holds {
    Rows(Count<Row, u64>),
    Cells(Count<Item, u64>, Count<Item, u8>),
}

/// The runs measured, so each is opened once.
#[derive(Default)]
pub(crate) struct Measured(BTreeMap<RunId, Closed>);

impl Measured {
    /// Forgets the runs that no entry of `index` names.
    pub(crate) fn keep(&mut self, index: &Index) {
        if self.0.is_empty() {
            return;
        }
        let named: BTreeSet<RunId> = index.iter().filter_map(|(_, known)| known.run).collect();
        self.0.retain(|run, _| named.contains(run));
    }
}

impl crate::Entries {
    /// The facts of the entry that `known` tells of, at `path` of `store`. Its run is opened where it is not measured yet.
    pub(crate) fn facts(&self, store: &Arc<Store>, path: &str, known: &Known) -> Facts {
        let Some(run) = known.run else {
            return known.unmeasured();
        };
        // a run just closed is still its writer's until its description says that it is whole; asked before the look, so one
        // closed in between is measured again the next time
        let is_open = store.is_run_open(run) || store.has_writer(run);
        if let Some(closed) = self.with(store, |held| held.measured.0.get(&run).cloned()) {
            return known.with(closed, is_open);
        }
        match measure(store, path, run) {
            Ok(closed) => {
                if !is_open {
                    self.with(store, |held| held.measured.0.insert(run, closed.clone()));
                }
                known.with(closed, is_open)
            }
            Err(error) => Facts { state: damaged(&error.to_string()), ..known.unmeasured() },
        }
    }
}

impl Known {
    /// What is said of an entry whose run tells nothing.
    fn unmeasured(&self) -> Facts {
        let (kind, state) = match &self.shape {
            Shape::Table { rows, columns } => {
                let rows = rows.unwrap_or(Count::new(0));
                (EntryKindOwned::Table { rows, columns: *columns }, EntryStateOwned::Whole)
            }
            Shape::Grid => {
                let kind = EntryKindOwned::Grid { cells: Count::new(0), axes: Count::new(0) };
                (kind, EntryStateOwned::Whole)
            }
            Shape::Recipe { steps, .. } => {
                let kind = EntryKindOwned::Recipe { steps: steps.as_ref().map_or(Count::new(0), |steps| *steps) };
                let state = steps.as_ref().map_or_else(|why| damaged(why), |_| EntryStateOwned::Whole);
                (kind, state)
            }
            Shape::File { media_type, .. } => {
                let media_type = media_type.as_deref().unwrap_or(UNKNOWN_FILE);
                (EntryKindOwned::File { media_type: crate::page::short(media_type) }, EntryStateOwned::Whole)
            }
            Shape::Setting { .. } => (EntryKindOwned::Setting, EntryStateOwned::Whole),
            Shape::Damaged(why) => {
                let kind = match self.root {
                    DataRoot::Settings => EntryKindOwned::Setting,
                    DataRoot::Files => EntryKindOwned::File { media_type: crate::page::short(UNKNOWN_FILE) },
                    DataRoot::Data | DataRoot::Scripts => EntryKindOwned::Table { rows: Count::new(0), columns: Count::new(0) },
                };
                (kind, damaged(why))
            }
        };
        let size = match &self.shape {
            Shape::File { size, .. } | Shape::Recipe { size, .. } | Shape::Setting { size } => *size,
            Shape::Table { .. } | Shape::Grid | Shape::Damaged(_) => Bytes::new(0),
        };
        Facts { kind, state, size, sources: Arc::default() }
    }

    fn with(&self, closed: Closed, is_open: bool) -> Facts {
        let Facts { mut kind, mut state, .. } = self.unmeasured();
        match (&mut kind, closed.holds) {
            (EntryKindOwned::Table { rows, .. }, Holds::Rows(now)) => {
                if matches!(self.shape, Shape::Table { rows: None, .. }) {
                    *rows = now;
                    state = if is_open {
                        EntryStateOwned::Growing
                    } else {
                        EntryStateOwned::EndedEarly
                    };
                }
            }
            (EntryKindOwned::Grid { cells, axes }, Holds::Cells(of, along)) => (*cells, *axes) = (of, along),
            _ => {}
        }
        Facts { kind, state, size: closed.size, sources: closed.sources }
    }
}

/// The state of an entry that does not read.
fn damaged(why: &str) -> EntryStateOwned {
    EntryStateOwned::Damaged { why: crate::page::short(why) }
}

/// What `run`, with the cells of the entry at `path`, holds and takes. No cell is read.
fn measure(store: &Store, path: &str, run: RunId) -> Result<Closed, DatasetError> {
    let holds = match eventfull_dataset::open(store, path)? {
        OpenDataset::Table(table) => Holds::Rows(Count::new(table.row_count().get())),
        OpenDataset::Grid(quantities) => {
            let axes = quantities.first().map_or(&[][..], |first| first.axes());
            let cells = axes.iter().map(|axis| u64::from(axis.count())).fold(1, u64::saturating_mul);
            let along = u8::try_from(axes.len()).unwrap_or(u8::MAX);
            Holds::Cells(Count::new(cells), Count::new(along))
        }
    };
    let size = match store.path_value(path).map(|value| crate::index::described(&value)) {
        Some(Ok(said)) => bytes_of(store, run, &said)?,
        _ => Bytes::new(0),
    };
    let inputs = store.run_record(run)?.inputs;
    Ok(Closed {
        holds,
        size,
        sources: inputs.iter().map(|input| input.run).collect(),
    })
}

/// What the cells that `said` describes, in `run`, take.
pub(crate) fn bytes_of(store: &Store, run: RunId, said: &DatasetOwned) -> Result<Bytes<u64>, DatasetError> {
    let tracks: Vec<TrackId> = match said {
        DatasetOwned::Table(table) => table.columns.iter().map(|column| column.track).collect(),
        DatasetOwned::Grid(grid) => grid.quantities.iter().map(|of| of.track).collect(),
        DatasetOwned::Unknown(_) => Vec::new(),
    };
    let reader = store.read_run(run)?;
    let mut size = 0_u64;
    for track in tracks {
        let taken = reader.track_bytes(track)?;
        size = size.saturating_add(taken.disk.unwrap_or_else(|| taken.ram()));
    }
    Ok(Bytes::new(size))
}
