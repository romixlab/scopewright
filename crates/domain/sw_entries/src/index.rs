//! What the descriptions at a project's paths say, each decoded once.

use eventfull_core::{PathContentOwned, PathValueOwned, RunId};
use eventfull_dataset::stored::{DatasetOwned, StoredConditionOwned, StoredConditionValueOwned};
use eventfull_orientation::{OrientationOwned, TrackOrientationsOwned};
use eventfull_store::{PathWatch, Store};
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api_types::{ActorId, DataRoot};
use sw_data_api::{KindFilter, WallTime};
use sw_items::project_setting;
use ww_si::units::{Item, Row};
use ww_si::{Bytes, Count, Nanos};

/// The folders of the tables and grids, of the files and of the settings.
const FOLDERS: [&str; 3] = ["data", "files", "settings"];
/// How many paths are taken from the store at once.
const PATHS_AT_ONCE: Count<Item, u32> = Count::new(1024);
/// The versions of a path that are looked at: the newest says who made it and when.
const NEWEST: Count<Item, u32> = Count::new(1);

/// What a description says that its entry is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Shape {
    /// `rows` is `None` until whoever writes it says that it is whole.
    Table {
        rows: Option<Count<Row, u64>>,
        columns: Count<Item, u32>,
    },
    Grid,
    /// A recipe with so many steps, or why it does not read, and the room it takes.
    Recipe {
        steps: Result<Count<Item, u32>, String>,
        size: Bytes<u64>,
    },
    File {
        /// What its first bytes said it is; none where that was not kept.
        media_type: Option<String>,
        size: Bytes<u64>,
    },
    Setting {
        size: Bytes<u64>,
    },
    /// It does not read, and why.
    Damaged(String),
}

/// What the project says at one path.
#[derive(Debug)]
pub(crate) struct Known {
    /// The folder it lies in, which says what a damaged one is.
    pub(crate) root: DataRoot,
    pub(crate) shape: Shape,
    /// The run with its cells.
    pub(crate) run: Option<RunId>,
    pub(crate) by: ActorId,
    pub(crate) changed: WallTime,
    /// What a search looks through, in lower case: a part a line.
    find: String,
}

impl Known {
    /// Whether it holds `text`, given in lower case.
    pub(crate) fn holds(&self, text: &str) -> bool {
        self.find.contains(text)
    }

    /// The kind that a list asks for the entry by; one that is damaged has the kind of its folder.
    pub(crate) fn filter(&self) -> KindFilter {
        match (self.root, &self.shape) {
            (DataRoot::Files, Shape::File { media_type: Some(media_type), .. }) if media_type.starts_with("image/") => KindFilter::Pictures,
            (DataRoot::Files, _) => KindFilter::Files,
            (DataRoot::Data, Shape::Recipe { .. }) => KindFilter::Recipes,
            (DataRoot::Data, _) => KindFilter::Datasets,
            (DataRoot::Scripts, _) => KindFilter::Scripts,
            (DataRoot::Settings, _) => KindFilter::Settings,
        }
    }
}

/// The entries of a store by path.
pub(crate) struct Index {
    watches: [PathWatch; FOLDERS.len()],
    known: BTreeMap<Arc<str>, Arc<Known>>,
}

impl Index {
    pub(crate) fn new(store: &Store) -> Self {
        // from before the first look, so nothing that changes meanwhile is missed
        let watches = FOLDERS.map(|folder| store.watch_paths(folder));
        let mut index = Self { watches, known: BTreeMap::new() };
        for folder in FOLDERS {
            index.look_below(store, folder);
        }
        index
    }

    fn look_below(&mut self, store: &Store, folder: &str) {
        let mut after: Option<String> = None;
        loop {
            let page = store.paths_below(folder, after.as_deref(), PATHS_AT_ONCE);
            for path in &page.paths {
                self.look_at(store, path);
            }
            after = page.paths.last().cloned();
            if !page.more || after.is_none() {
                return;
            }
        }
    }

    /// Takes in what changed since the last call; whether something did.
    pub(crate) fn follow(&mut self, store: &Store) -> bool {
        let mut changes = Vec::new();
        for watch in &mut self.watches {
            changes.extend(watch.poll());
        }
        for change in &changes {
            self.look_at(store, &change.path);
        }
        !changes.is_empty()
    }

    /// The entry at `path`, with the index's own copy of the path.
    pub(crate) fn get(&self, path: &str) -> Option<(Arc<str>, Arc<Known>)> {
        self.known.get_key_value(path).map(|(path, known)| (Arc::clone(path), Arc::clone(known)))
    }

    /// The entries in the order of their paths.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&Arc<str>, &Arc<Known>)> {
        self.known.iter()
    }

    fn look_at(&mut self, store: &Store, path: &str) {
        match store.path_value(path) {
            Some(value) => self.known.insert(Arc::from(path), Arc::new(known(store, path, &value))),
            None => self.known.remove(path),
        };
    }
}

/// What `value`, at a path below `root`, says: what it is, the run with its cells, and the texts it is found by.
fn told(root: DataRoot, value: &PathValueOwned) -> (Shape, Option<RunId>, String) {
    match root {
        DataRoot::Files => return (file(value), None, String::new()),
        DataRoot::Settings => return setting(value),
        DataRoot::Data | DataRoot::Scripts => {}
    }
    if let Some((shape, note)) = recipe(value) {
        return (shape, None, note);
    }
    match described(value) {
        Ok(DatasetOwned::Table(table)) => {
            let columns = table.columns.iter().flat_map(|column| [column.name.as_str(), column.unit.as_str()]);
            let texts = found_by(columns, &table.conditions, &table.note);
            let columns = Count::new(u32::try_from(table.columns.len()).unwrap_or(u32::MAX));
            let rows = table.rows.map(Count::new);
            (Shape::Table { rows, columns }, Some(table.run), texts)
        }
        Ok(DatasetOwned::Grid(grid)) => {
            let quantities = grid.quantities.iter().flat_map(|of| [of.name.as_str(), of.unit.as_str()]);
            (Shape::Grid, Some(grid.run), found_by(quantities, &grid.conditions, &grid.note))
        }
        Ok(DatasetOwned::Unknown(_)) => (Shape::Damaged("a newer version wrote it".to_owned()), None, String::new()),
        Err(why) => (Shape::Damaged(why), None, String::new()),
    }
}

/// The recipe `value` is, with what it is for; `None` for anything else.
fn recipe(value: &PathValueOwned) -> Option<(Shape, String)> {
    let recipe = sw_recipes::recipe_of(value)?;
    let size = match &value.content {
        PathContentOwned::Typed(item) => Bytes::new(u64::try_from(item.value.len()).unwrap_or(u64::MAX)),
        _ => Bytes::new(0),
    };
    let (steps, note) = match recipe {
        Ok(recipe) => {
            let steps = Count::new(u32::try_from(recipe.steps.len()).unwrap_or(u32::MAX));
            (Ok(steps), recipe.note.into_inner())
        }
        Err(_) => (Err("the recipe at its path does not read".to_owned()), String::new()),
    };
    Some((Shape::Recipe { steps, size }, note))
}

/// What `value`, at `path` of `store`, says.
fn known(store: &Store, path: &str, value: &PathValueOwned) -> Known {
    // the index looks below the roots alone
    let root = DataRoot::split(path).map_or(DataRoot::Data, |(root, _)| root);
    let (shape, run, texts) = told(root, value);
    let newest = store.path_trail(path, NEWEST).steps.pop().map(|step| step.version.by);
    Known {
        root,
        shape,
        run,
        by: newest.map_or(ActorId(0), |by| by.actor),
        changed: WallTime::new(Nanos::new(newest.map_or(0, |by| by.wall.0))),
        find: format!("{path}\n{texts}").to_lowercase(),
    }
}

/// The file that `value`, at a path of a file, holds.
fn file(value: &PathValueOwned) -> Shape {
    match &value.content {
        PathContentOwned::Blob(kept) => Shape::File {
            media_type: kept.media_type.clone(),
            size: Bytes::new(kept.blob.len),
        },
        PathContentOwned::Typed(_) | PathContentOwned::Unknown(_) => Shape::Damaged("what lies at its path is no file".to_owned()),
    }
}

/// The setting that `value`, at a path of a setting, holds; it is found by its value too, the orientation of a track by its words.
fn setting(value: &PathValueOwned) -> (Shape, Option<RunId>, String) {
    let held = match &value.content {
        PathContentOwned::Typed(item) => {
            project_setting::read(&item.ty.krate.crate_id, &item.ty.path, &item.value).or_else(|| orientation(value))
        }
        PathContentOwned::Blob(_) | PathContentOwned::Unknown(_) => None,
    };
    match held {
        Some(text) => (Shape::Setting { size: Bytes::new(text.len() as u64) }, None, text),
        None => (
            Shape::Damaged("what lies at its path is no setting of this version".to_owned()),
            None,
            String::new(),
        ),
    }
}

/// How a track says an orientation, in words, where `value` holds that.
fn orientation(value: &PathValueOwned) -> Option<String> {
    let held = TrackOrientationsOwned::read(value).ok()?;
    let words: Vec<String> = held.orientations.iter().map(OrientationOwned::words).collect();
    Some(words.join("; "))
}

/// The description that `value` holds, or why there is none.
pub(crate) fn described(value: &PathValueOwned) -> Result<DatasetOwned, String> {
    match &value.content {
        PathContentOwned::Typed(item) => DatasetOwned::from_item(item).map_err(|error| error.to_string()),
        _ => Err("what lies at its path describes no table and no grid".to_owned()),
    }
}

/// The texts beside its path that an entry is found by, one a line.
fn found_by<'a>(columns: impl Iterator<Item = &'a str>, conditions: &'a [StoredConditionOwned], note: &'a str) -> String {
    let conditions = conditions.iter().map(|condition| match &condition.value {
        StoredConditionValueOwned::Number(number) => format!("{} = {} {}", condition.name, number.value, number.unit),
        StoredConditionValueOwned::Text(text) => format!("{} = {text}", condition.name),
        StoredConditionValueOwned::Unknown(_) => condition.name.clone(),
    });
    let mut lines: Vec<String> = columns.filter(|text| !text.is_empty()).map(str::to_owned).collect();
    lines.extend(conditions);
    lines.push(note.to_owned());
    lines.join("\n")
}
