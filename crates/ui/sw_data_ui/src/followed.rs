//! What lies at a path of the project in front, opened off the frame and looked at again with each change of the project's
//! data: rows that came are taken in, and a table that took the place of another is told.

mod kept;

use crate::file::OpenFile;
use crate::finder::Place;
use crate::open::name_of;
use crate::reading::Reader;
use egui::Ui;
use eventfull_core::{BlobRef, RunId};
use eventfull_dataset::{OpenDataset, StoredCells, StoredRows, TableSource as _, TableState};
use eventfull_store::Store;
use std::sync::Arc;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{DataError, PathError};
use sw_api::sw_session_api::ChangeKind;
use sw_data::files::{Elsewhere, FileKey, Reads};
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_theme::Tone;
use ve_theme::props::{hint, notice};
use ve_widget::context::Context;
use ww_si::Millis;

/// How soon a look that failed is made again.
const AGAIN: Millis<u32> = Millis::new(3_000);
/// How soon a table that grows is looked at again when nothing tells of its rows.
const GROWS: Millis<u32> = Millis::new(1_000);

/// Tells the store of the project in front, and a number that moves when that is another one.
pub struct InFront {
    /// Its store.
    pub store: Box<dyn Fn() -> Arc<Store> + Send + Sync>,
    /// How many times it was another one.
    pub moves: Box<dyn Fn() -> u64 + Send + Sync>,
}

impl InFront {
    /// The project in front in the window of the tile that `cx` is of; `None` in a window without the app's commands.
    pub fn of(cx: &Context) -> Option<Self> {
        let commands = sw_panels::commands(cx)?;
        let counts = commands.clone();
        Some(Self {
            store: Box::new(move || commands.captures().store().clone()),
            moves: Box::new(move || counts.stores()),
        })
    }
}

/// Finds an entry of another place than the project; it may wait for a disk.
pub type FindElsewhere = Arc<dyn Fn(&DataRefOwned) -> Result<Elsewhere, DataError> + Send + Sync>;

/// What lies at a path, opened.
#[derive(Clone)]
pub enum Opened {
    /// A table, by its rows.
    Table(Arc<StoredRows>),
    /// A grid, by its quantities.
    Grid(Vec<Arc<StoredCells>>),
    /// A file.
    File(OpenFile),
}

/// An entry that was opened: from which store, and the runs that its path named then.
#[derive(Clone)]
struct Held {
    /// Of a file of a folder: none.
    store: std::sync::Weak<Store>,
    /// The project of another place, which only this holds open.
    _keeps: Option<Arc<Store>>,
    /// What a file of a folder is known by.
    key: Option<FileKey>,
    runs: Vec<RunId>,
    /// The bytes, where it is a file.
    blob: Option<BlobRef>,
    opened: Opened,
}

/// What is new at the path.
pub enum Look {
    /// The same as before lies there, its new rows taken in.
    Same,
    /// Another table, grid or file than before lies there.
    Other(Opened),
    /// Nothing lies there.
    Gone,
}

/// What a look at the path found.
enum Found {
    /// The entry held, its new rows taken in.
    Same(Held),
    Other(Held),
    Gone,
}

/// Looks at the entry `at` of another place, which `find` finds, where `held` was opened before. It reads the disk.
fn look_elsewhere(find: &FindElsewhere, reads: &Arc<Reads>, at: &DataRefOwned, held: Option<Held>) -> Result<Found, Failed> {
    use PathError::{NoPlace, NothingThere};
    let failed = |error: DataError| Failed::new(error.to_string());
    let source = match find(at) {
        Ok(Elsewhere::Stored { store, path }) => {
            return Ok(match look(&store, reads, (&at.place, &path), held)? {
                Found::Other(held) => Found::Other(Held { _keeps: Some(store), ..held }),
                look => look,
            });
        }
        Ok(Elsewhere::File(source)) => source,
        Err(DataError::Path { why: NothingThere | NoPlace }) => return Ok(Found::Gone),
        Err(error) => return Err(failed(error)),
    };
    let key = Some(source.key());
    if let Some(held) = held.filter(|held| held.key == key) {
        return Ok(Found::Same(held));
    }
    let file = kept::of_place(source, reads, at).map_err(failed)?;
    Ok(Found::Other(Held {
        store: std::sync::Weak::new(),
        _keeps: None,
        key,
        runs: Vec::new(),
        blob: None,
        opened: Opened::File(file),
    }))
}

/// Looks at `path` of `store`, the project of `place`, where `held` was opened before. It reads the disk.
fn look(store: &Arc<Store>, reads: &Arc<Reads>, (place, path): (&DataPlaceOwned, &str), held: Option<Held>) -> Result<Found, Failed> {
    let Some(value) = store.path_value(path) else {
        return Ok(Found::Gone);
    };
    let blob = kept::blob_of(&value);
    if let Some(held) = held
        && core::ptr::eq(held.store.as_ptr(), Arc::as_ptr(store))
        && held.runs == value.runs
        && held.blob == blob
    {
        if let Opened::Table(rows) = &held.opened {
            rows.refresh(store).map_err(|error| Failed::new(error.to_string()))?;
        }
        return Ok(Found::Same(held));
    }
    let held = |opened| {
        Found::Other(Held {
            store: Arc::downgrade(store),
            _keeps: None,
            key: None,
            runs: value.runs,
            blob,
            opened,
        })
    };
    if let Some(file) = kept::open(store, reads, (place, path)) {
        return Ok(held(Opened::File(file)));
    }
    let opened = match eventfull_dataset::open(store, path).map_err(|error| Failed::new(error.to_string()))? {
        OpenDataset::Table(rows) => Opened::Table(Arc::from(rows)),
        OpenDataset::Grid(quantities) => Opened::Grid(quantities.into_iter().map(Arc::new).collect()),
    };
    Ok(held(opened))
}

/// What lies at one path of the project in front, followed.
pub struct Followed {
    at: DataRefOwned,
    reader: Reader,
    in_front: Arc<InFront>,
    /// Finds the entry, where it is one of another place.
    elsewhere: Option<FindElsewhere>,
    /// What the parts of a file read last tell of the next.
    reads: Arc<Reads>,
    feed: Feed<Found, Failed, Changes>,
    /// The number of [`InFront::moves`] at the last look.
    moves: u64,
    held: Option<Held>,
    failed: Option<String>,
}

impl Followed {
    /// What lies at `path` of the project that `in_front` tells, followed through `api` and read through `reader`. A tile of
    /// several entries shares one `in_front`.
    pub fn new(api: Api, reader: Reader, in_front: impl Into<Arc<InFront>>, path: DataPathOwned) -> Self {
        let in_front = in_front.into();
        Self {
            at: DataRefOwned { place: DataPlaceOwned::Project, path },
            reader,
            moves: (in_front.moves)(),
            in_front,
            elsewhere: None,
            reads: Arc::default(),
            feed: sw_panels::following(api, |kind| matches!(kind, ChangeKind::Data)),
            held: None,
            failed: None,
        }
    }

    /// The entry at the same path of `place`, another than the project, which `find` finds.
    #[must_use]
    pub(crate) fn in_place(self, place: DataPlaceOwned, find: FindElsewhere) -> Self {
        Self {
            at: DataRefOwned { place, ..self.at },
            elsewhere: Some(find),
            ..self
        }
    }

    /// Whether it is an entry of another place than the project.
    pub(crate) const fn is_elsewhere(&self) -> bool {
        self.elsewhere.is_some()
    }

    /// Where it lies.
    pub const fn at(&self) -> &DataRefOwned {
        &self.at
    }

    /// The store of the project in front.
    pub fn store(&self) -> Arc<Store> {
        (self.in_front.store)()
    }

    /// The project that what lies there was opened in, while it is open.
    pub(crate) fn opened_in(&self) -> Option<Arc<Store>> {
        self.held.as_ref().and_then(|held| held.store.upgrade())
    }

    /// Why the last look failed, where it did.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// Whether the last look failed.
    pub const fn has_failed(&self) -> bool {
        self.failed.is_some()
    }

    /// What is new since the last call; never waits. Call it once a frame.
    pub fn poll(&mut self, ctx: &egui::Context) -> Vec<Look> {
        let moves = (self.in_front.moves)();
        if moves != self.moves {
            self.moves = moves;
            self.feed.read_within(ctx, core::time::Duration::ZERO);
        }
        let read = || {
            let (at, held, reads) = (self.at.clone(), self.held.clone(), Arc::clone(&self.reads));
            // taken in the frame: another project may be in front as the look runs
            let from = self.elsewhere.clone().ok_or_else(|| (self.in_front.store)());
            self.reader.once("data.look", move || match &from {
                Ok(find) => look_elsewhere(find, &reads, &at, held),
                Err(store) => look(store, &reads, (&at.place, at.path.0.as_str()), held),
            })
        };
        let found: Vec<Found> = self.feed.poll(ctx, read).into_iter().filter_map(Result::ok).collect();
        if !found.is_empty() {
            self.failed = None;
        }
        let looks = found.into_iter().map(|found| self.take(found)).collect();
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, AGAIN) {
            self.failed = Some(why);
        } else if let Some(Held { opened: Opened::Table(rows), .. }) = &self.held
            && rows.state() == TableState::Growing
        {
            self.feed.read_within(ctx, GROWS.into());
        }
        looks
    }

    fn take(&mut self, found: Found) -> Look {
        match found {
            Found::Same(held) => {
                self.held = Some(held);
                Look::Same
            }
            Found::Other(held) => {
                let opened = held.opened.clone();
                self.held = Some(held);
                Look::Other(opened)
            }
            Found::Gone => {
                self.held = None;
                Look::Gone
            }
        }
    }

    /// Says why the last look failed, where it did.
    pub fn failed_ui(&self, ui: &mut Ui) {
        if let Some(why) = &self.failed {
            let name = name_of(&self.at);
            notice(ui, Tone::Crit, format!("{name} could not be read: {}", sw_panels::shown(why)));
        }
    }

    /// Says that nothing lies at the path.
    pub fn gone_ui(&self, ui: &mut Ui) {
        let path = sw_panels::shown(&self.at.path.0);
        let place = Place::of(&self.at.place).unwrap_or_default().title();
        drop(hint(
            ui,
            format!("{place} has nothing at {path}. The tile shows it as soon as something lies there."),
        ));
    }
}
