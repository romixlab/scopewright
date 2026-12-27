//! A library, a project beside it, and what they hold.

use core::ops::ControlFlow;
use eventfull_core::{Actor, ActorId as StoreActor, ProducerOwned, RunRecordOwned};
use eventfull_dataset::{Column, Columns, Condition, Conditions, HeldTable, Values};
use eventfull_store::{Store, StoreOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_data::files::FileWriter;
use sw_data::tables::{Maker, Place, StoreSink, write_table};
use sw_data_api::{DataError, EntryInfoOwned, EntryQueryOwned, EntrySort};
use sw_places::{Keeping, NotCopied, Places, Room, TakenScript, TakingIn};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;
use ww_version::{FullVersionOwned, VersionOwned};

pub(crate) const GAIN: &str = "data/sweeps/gain";

pub(crate) struct Bench {
    pub(crate) root: tempfile::TempDir,
    pub(crate) places: Arc<Places>,
    pub(crate) store: Arc<Store>,
}

pub(crate) fn len<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short enough")
}

pub(crate) fn on_pc(path: &str) -> DataRefOwned {
    DataRefOwned { place: DataPlaceOwned::Pc, path: DataPathOwned(len(path)) }
}

pub(crate) fn in_place(name: &str, path: &str) -> DataRefOwned {
    DataRefOwned {
        place: DataPlaceOwned::Attached(len(name)),
        path: DataPathOwned(len(path)),
    }
}

pub(crate) fn maker() -> Maker {
    Maker {
        by: Actor { id: StoreActor(1), session: 0 },
        record: RunRecordOwned {
            producer: ProducerOwned {
                id: "test".into(),
                version: FullVersionOwned::new("sw_places".into(), VersionOwned::new(0, 1, 0)),
                git_sha: String::new(),
            },
            settings: None,
            inputs: Vec::new(),
            covers: None,
            covers_parts: Vec::new(),
            application: None,
            aliases: Vec::new(),
        },
    }
}

/// A drive with so many bytes free, of which none has to stay.
pub(crate) fn room(free: u64) -> Room {
    Room {
        keep: Bytes::new(0),
        free: Arc::new(move || Some(Bytes::new(free))),
    }
}

pub(crate) fn project(path: &Path) -> Arc<Store> {
    Arc::new(Store::open(path, StoreOptions::deterministic()).expect("a project"))
}

/// Puts a table with the column `gain` in dB at `at`, one condition and a note.
pub(crate) fn put_table(store: &Arc<Store>, at: &str, gains: &[f64]) {
    let conditions = Conditions::new(vec![Condition::text("board", "A7")]).expect("a condition");
    let place = Place {
        path: at.to_owned(),
        conditions: conditions.clone(),
        note: "from the bench".to_owned(),
        replace: true,
    };
    let columns = Columns::new(vec![Column::number("gain", "dB")]).expect("a column");
    let table = HeldTable::new(columns, conditions, vec![Values::Numbers(gains.to_vec())]).expect("a table");
    let sink = StoreSink::new(store, place, maker());
    write_table(sink, &table, &mut |_rows| ControlFlow::Continue(()))
        .expect("written")
        .expect("not stopped");
}

pub(crate) fn put_file(store: &Arc<Store>, at: &str, bytes: &[u8]) {
    let mut file = FileWriter::begin(store, at, true).expect("a free path");
    file.write(bytes).expect("written");
    file.finish(maker().by, None).expect("listed");
}

/// Whether the entry of `store` at `at` has these gains, its condition and its note.
pub(crate) fn has_gains(store: &Store, at: &str, gains: &[f64]) -> bool {
    use eventfull_dataset::{ColumnIndex, OpenDataset, TableSource as _};
    let OpenDataset::Table(table) = sw_data::tables::open(store, at).expect("a table") else {
        return false;
    };
    let page = table.rows(&[ColumnIndex::new(0)], table.all_rows()).expect("rows");
    let is_same = matches!(page.column(ColumnIndex::new(0)), Some(Values::Numbers(found)) if found == gains);
    is_same && table.conditions().iter().count() == 1 && table.description().note == "from the bench"
}

impl Bench {
    pub(crate) fn new() -> Self {
        let root = tempfile::tempdir().expect("scratch");
        let store = project(&root.path().join("p.wwt"));
        let places = Arc::new(Places::new(root.path().join("library")));
        Self { root, places, store }
    }

    pub(crate) fn library(&self, path: &str) -> PathBuf {
        self.root.path().join("library").join(path)
    }

    pub(crate) fn keep(&self, paths: &[&str], replace: bool) -> Result<(), DataError> {
        let keeping = Keeping::new(&self.places, &self.store, paths, replace)?;
        keeping
            .write((&maker(), &room(u64::MAX)), &|_clock| None, &mut |_done| ControlFlow::Continue(()))
            .map_err(why)
    }

    pub(crate) fn take(&self, entries: &[DataRefOwned], replace: bool) -> Result<Vec<TakenScript>, DataError> {
        let (taking, scripts) = TakingIn::new(&self.places, &self.store, entries, replace)?;
        taking
            .write((&maker(), &room(u64::MAX)), &|_path| {}, &mut |_done| ControlFlow::Continue(()))
            .map_err(why)?;
        Ok(scripts)
    }

    pub(crate) fn list(&self, place: DataPlaceOwned) -> Vec<EntryInfoOwned> {
        let all = EntryQueryOwned {
            place,
            under: None,
            kind: None,
            text: None,
            sort: EntrySort::Path,
        };
        self.places.page(&all, None).expect("listed").entries.into_inner()
    }

    pub(crate) fn paths(&self, place: DataPlaceOwned) -> Vec<String> {
        self.list(place).into_iter().map(|entry| entry.path.0.into_inner()).collect()
    }
}

fn why(not: NotCopied) -> DataError {
    match not {
        NotCopied::Refused { why, .. } => why,
        NotCopied::Stopped => panic!("nobody stopped it"),
    }
}
