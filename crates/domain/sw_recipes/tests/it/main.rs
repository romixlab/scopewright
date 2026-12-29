//! Recipes over a project on disk, with the steps that come with the app.

mod again;
mod chain;
mod kept;
mod series;
mod stale;

use core::ops::ControlFlow;
use eventfull_core::{Actor, ActorId as StoreActor, ProducerOwned, RunRecordOwned};
use eventfull_dataset::{Column, Columns, Conditions, HeldTable, OpenDataset, Role, StoredRows, TableSource as _, Values, scan};
use eventfull_store::{Store, StoreOptions};
use std::path::Path;
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data::tables::{Maker, Place, StoreSink, StoredAt, write_table};
use sw_data_api::RecipesErrorOwned;
use sw_items::recipe::{RecipeColumnOwned, RecipeInputOwned, RecipeOwned, RecipeStepOwned, RecipeTableOwned};
use sw_modules::{InUse, StartedBy, Stopping};
use sw_recipes::{NewResult, Ran, Ready, Runs};
use sw_step_tries::{Caller, Memory, Room};
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_version::{FullVersionOwned, VersionOwned};

const SAMPLE: &str = "data/samples/one";
const RESULT: &str = "data/fits/one";
const RECIPE: &str = "data/recipes/usual";
const BAND: f64 = 100.0;
const SPIKE_ROW: usize = 40;

fn store(root: &Path) -> Arc<Store> {
    Arc::new(Store::open(&root.join("p.wwt"), StoreOptions::deterministic()).expect("a project"))
}

fn by() -> Actor {
    Actor { id: StoreActor(0), session: 0 }
}

fn maker() -> Maker {
    Maker {
        by: by(),
        record: RunRecordOwned {
            producer: ProducerOwned {
                id: "test".into(),
                version: FullVersionOwned::new("sw_recipes".into(), VersionOwned::new(0, 1, 0)),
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

fn len<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short enough")
}

/// A curve over 200 rows: a band at [BAND] on a slope, and a spike at [SPIKE_ROW].
fn sample() -> HeldTable {
    scan_of(0)
}

/// The scan at `scan` of [sample]: the same curve with another noise.
fn scan_of(scan: usize) -> HeldTable {
    let across: Vec<f64> = (0..200).map(f64::from).collect();
    let mut values: Vec<f64> = across.iter().map(|x| 10.0 + x / 50.0 + 40.0 / (1.0 + ((x - BAND) / 4.0).powi(2))).collect();
    // no curve of the steps is without noise
    for (at, value) in values.iter_mut().enumerate() {
        *value += [0.02, -0.01, 0.0, 0.01, -0.02][(at + scan) % 5];
    }
    values[SPIKE_ROW] += 500.0;
    let mut x = Column::number("x", "mm");
    x.role = Role::Independent;
    let columns = Columns::new(vec![x, Column::number("y", "V")]).expect("columns");
    HeldTable::new(columns, Conditions::default(), vec![Values::Numbers(across), Values::Numbers(values)]).expect("a table")
}

/// Puts `table` at `path` as an import does.
fn put_table(store: &Arc<Store>, path: &str, table: &HeldTable, replace: bool) -> StoredAt {
    let place = Place {
        path: path.to_owned(),
        conditions: Conditions::default(),
        note: String::new(),
        replace,
    };
    let sink = StoreSink::new(store, place, maker());
    write_table(sink, table, &mut |_| ControlFlow::Continue(())).expect("written").expect("listed")
}

/// The step `id` of the app with the settings `settings`, on the columns that suit.
fn step(id: &str, settings: &str) -> RecipeStepOwned {
    RecipeStepOwned {
        module: len(sw_steps::MODULE),
        step: len(id),
        says_version: len(""),
        is_on: true,
        settings: len(settings),
        inputs: MaxLen::default(),
    }
}

/// The settings `fields` of the group `name` of the app's steps.
fn group(name: &str, fields: &str) -> String {
    format!(r#"{{"{}.{name}": {fields}}}"#, sw_steps::MODULE)
}

fn recipe(steps: Vec<RecipeStepOwned>) -> RecipeOwned {
    RecipeOwned { note: len(""), steps: MaxLen::new(steps).expect("few") }
}

/// Spikes, baseline and a fit, as a person would run them on each sample.
fn usual() -> RecipeOwned {
    recipe(vec![step("spikes", ""), step("baseline", ""), step("fit", "")])
}

fn input(place: u8, table: RecipeTableOwned, columns: &[(&str, u8)]) -> RecipeInputOwned {
    let columns = columns
        .iter()
        .map(|(name, need)| RecipeColumnOwned { name: len(name), need: Index::new(u16::from(*need)) });
    RecipeInputOwned {
        input: Index::new(u16::from(place)),
        table,
        columns: MaxLen::new(columns.collect()).expect("few"),
    }
}

/// Runs `recipe`, which lies `at` a path, on the table at `path`.
fn ran_as(store: &Store, recipe: RecipeOwned, at: Option<&str>, path: &str) -> Result<Ran, RecipesErrorOwned> {
    let caller = Caller { id: ActorId(1), counts_to: ActorId(1), is_person: true };
    let room = Room::new(&Arc::new(Memory::default()), caller);
    let runs = Runs { store, table: path, by: StartedBy::Person, room: &room };
    let stopping: Stopping = Arc::new(|| false);
    Ready::new(&InUse::own(), recipe, at.map(str::to_owned))?.run(&runs, &stopping, &|_, _| {})
}

fn ran(store: &Store, recipe: RecipeOwned) -> Result<Ran, RecipesErrorOwned> {
    ran_as(store, recipe, None, SAMPLE)
}

fn keep(store: &Arc<Store>, ran: Ran, path: &str, replace: bool) -> Result<Vec<String>, RecipesErrorOwned> {
    let new = NewResult {
        path: path.to_owned(),
        replace,
        seen: None,
        note: "by the usual steps".into(),
        maker: maker(),
    };
    let kept = ran.keep(store, new, &|| None, &mut || ControlFlow::Continue(()))?;
    Ok(kept.into_iter().map(|kept| kept.path).collect())
}

fn stored(store: &Store, path: &str) -> StoredRows {
    match sw_data::tables::open(store, path).expect("it opens") {
        OpenDataset::Table(table) => *table,
        OpenDataset::Grid(_) => panic!("{path} is a table"),
    }
}

fn names(store: &Store, path: &str) -> Vec<String> {
    stored(store, path).columns().iter().map(|column| column.name.clone()).collect()
}

/// The numbers of the column `name` of the table at `path`.
fn numbers(store: &Store, path: &str, name: &str) -> Vec<f64> {
    let table = stored(store, path);
    let at = table.columns().find(name).expect("the column");
    let mut all = Vec::new();
    let go = scan(&table, &[at], table.all_rows(), |page| {
        let (_, Values::Numbers(numbers)) = &page.columns()[0] else {
            panic!("{name} has numbers")
        };
        all.extend_from_slice(numbers);
        ControlFlow::Continue(())
    });
    go.expect("its rows");
    all
}
