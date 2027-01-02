//! A capture: the eventfull run, its tracks, and the writers that turn device streams and observed properties into
//! items.
//!
//! [Captures] is the session's eventfull [Store] on the session's own clock ([SessionClock]): in memory, kept whole
//! and spilled to a project file on disk ([Captures::kept], [Captures::spill]), or, natively, in a project file
//! ([Captures::open], [Captures::transfer]). The crate `sw_project_file` keeps a project's file and its folder of files
//! together.
//! [Capture] is one run being written, to which a track is added at any time: one of the session's own items
//! ([Capture::add_events]), a device stream's ([Capture::add_device]), or samples on a fixed grid, such as a sound
//! file's ([Capture::add_series]).
//! [Recorder] writes the items of the streams of a recording on their tracks; the crate `sw_sound_take` records a
//! sound card's.
//! [RunWithLate] reads a run with the items that came late to it in their place.

mod batched;
mod bytes;
mod carried;
mod device;
mod events;
mod files;
mod finish;
mod head;
mod in_file;
mod keep;
mod kept_off;
mod lanes;
mod late;
mod origin;
mod record;
mod remove;
mod series;
mod shown;
mod stamp;

use eventfull_core::{InputReadOwned, ProducerOwned, RunRecordOwned, TrackIdentityOwned, TrackReadOwned, TypedItemOwned};
use eventfull_store::{
    BankOptions, BankWriter, CloseAs, EventsChain, EventsOptions, EventsWriter, MEMORY_PIECE_BYTES_MAX, MemoryBound, ProjectOptions,
    RunOptions, SeriesChain, SeriesWriter, Store, StoreError, StoreOptions, StoreWriter, describe,
};
use eventfull_time::{At, ClockError, Rounding};
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock, Weak};
use sw_items::ItemCrate;
use sw_session_clock::{PRODUCER, Placement, RunPlace, SessionClock, WALL_CLOCK};
use ww_si::Count;
use ww_si::exact_units::{Bytes, Ratio64};
use ww_si::units::Byte;
use ww_tape::ClockNum;
use ww_tape::{TrackDefOwned, TrackRepeat};
use ww_version::{FullVersion, FullVersionOwned, VersionOwned};

use carried::Carried;
pub use device::{DEVICE_DIMENSION, DeviceSource, DeviceTrackError, END_ESTIMATED, End, Extent, MODULE_DIMENSION, TrackShape, bundle_hash};
pub use eventfull_core::{Actor, ActorDefOwned, ActorId, ActorKind, CallOwned, FactRef, RunId, StoreNote, TrackHints, TrackId};
pub use eventfull_store;
pub use eventfull_time::{Clock, ClockKey, ClockMap, Tick, TickSpan, Ticks};
pub use events::EventsTrack;
pub use finish::Unwritten;
pub use in_file::{FILE_ROLE, path_in_file};
pub use kept_off::{is_kept_off, is_taken_off, runs_on_timeline};
pub use lanes::TrackNames;
pub use late::{RunWithLate, home_of};
pub use origin::DeviceOrigin;
pub use record::{Input, Items, Now, OpenStream, Recorder, RecorderTask};
pub use remove::RemoveError;
pub use series::SeriesTrack;
pub use stamp::is_timed;
pub use sw_clock::{ClockFollower, DeviceClock};
pub use sw_session_clock::{ClockPlace, OtherSteps, clock_on};

/// Most bytes a store of [Captures::in_memory] holds; past it the oldest pieces of every run go.
pub(crate) const STORE_MAX: Count<Byte, u64> = Count::new(256 << 20);
/// The actor of the store's own calls: the app, apart from every person and agent.
pub(crate) const APP: ActorId = ActorId(0);

/// The key of the track that `segments` name among the app's own, for a track that another crate defines.
pub fn track_key(segments: &[ww_tape::Segment<'_>]) -> ww_tape::TrackKey {
    ww_tape::track_key(sw_track_defs::TRACK_KEY_ROOT, segments)
}

/// `mutex` locked: the crate's one way to take a lock.
pub(crate) fn locked<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().expect("a panic while a writer was held poisoned it")
}

/// A capture could not be made or written.
#[derive(Debug)]
pub enum CaptureError {
    /// The store refused.
    Store(StoreError),
    /// The host clock could not be made.
    Clock(ClockError),
    /// A device stream has no track.
    Device(DeviceTrackError),
    /// The clock of a file stands nowhere on the session's: its start lies past the years a clock's ticks reach.
    Unplaced(ClockKey),
    /// A clock counts in other steps than nanoseconds, where only those are taken.
    Steps(OtherSteps),
}

impl core::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            CaptureError::Store(_) => f.write_str("the capture store refused"),
            CaptureError::Clock(_) => f.write_str("the host clock could not be made"),
            CaptureError::Device(_) => f.write_str("a device stream has no track"),
            CaptureError::Unplaced(_) => f.write_str("a file cannot start that far from the session"),
            CaptureError::Steps(error) => error.fmt(f),
        }
    }
}

impl core::error::Error for CaptureError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            CaptureError::Store(e) => Some(e),
            CaptureError::Clock(e) => Some(e),
            CaptureError::Device(e) => Some(e),
            CaptureError::Unplaced(_) | CaptureError::Steps(_) => None,
        }
    }
}

impl From<OtherSteps> for CaptureError {
    fn from(error: OtherSteps) -> Self {
        Self::Steps(error)
    }
}

impl CaptureError {
    /// Whether the store refused because it is closed ([Captures::close]).
    pub fn closed(&self) -> bool {
        matches!(self, Self::Store(StoreError::Refused(eventfull_store::Refused::ProjectClosed)))
    }

    /// Whether the project file was refused because another writer holds it, in this process or another.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn locked(&self) -> bool {
        let mut cause: Option<&(dyn core::error::Error + 'static)> = core::error::Error::source(self);
        while let Some(error) = cause {
            if matches!(error.downcast_ref::<ww_tape_fs::FsError>(), Some(ww_tape_fs::FsError::Locked(_))) {
                return true;
            }
            cause = error.source();
        }
        false
    }
}

impl From<StoreError> for CaptureError {
    fn from(e: StoreError) -> Self {
        CaptureError::Store(e)
    }
}

/// What a store in memory holds in memory ([Captures::held]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// Bytes of its pieces in memory, the one written too.
    pub bytes: Count<Byte, u64>,
    /// Bytes of the oldest pieces it dropped at its bound, since it began: of a store that drops ([Captures::kept]).
    pub dropped: Count<Byte, u64>,
    /// It holds its most: data is refused until it spills. A store that drops is never full.
    pub full: bool,
}

/// The session's captures: one eventfull store, its runs on the session's clock.
#[derive(Clone)]
pub struct Captures {
    store: Arc<Store>,
    session: SessionClock,
    clock: Clock,
    wall: Clock,
    /// Where the clocks of the project's runs sit on the session's: as of the open, then of each file run placed. A
    /// write puts a whole new placement, so a lock a panic poisoned still holds a whole one and is read on.
    placement: Arc<RwLock<Arc<Placement>>>,
    /// Who makes the store's own calls: the app, in this session.
    actor: Actor,
    /// The most a store of [Self::kept] holds in memory; `None` for any other.
    memory_max: Option<Count<Byte, u64>>,
    /// A store of [Self::kept] drops its oldest pieces at `memory_max`, until it spills.
    drops: bool,
    /// The API bundles every run carries: those of the item crates the app writes.
    bundles: Vec<Carried>,
    /// The lanes of the store, for their names.
    lanes: lanes::Lanes,
    /// How far the sources written now are behind (REC-26).
    delays: sw_delay::Delays,
    /// The keep rules of the tracks, and the decoders these wait for (REC-27).
    keeps: sw_keeps::Keeps,
    /// The ended runs whose newest data is in memory only (REC-27).
    unfinished: finish::Unfinished,
    /// The runs begun on it show nothing by themselves, until a put shows them.
    keeps_back: bool,
}

impl Captures {
    /// A store in memory of at most 256 MiB, its runs on `clock`, its oldest pieces dropped past it: for what
    /// nobody keeps.
    ///
    /// # Errors
    ///
    /// [CaptureError] when the store or the clock cannot be made.
    pub fn in_memory(clock: SessionClock) -> Result<Self, CaptureError> {
        Self::in_memory_up_to(STORE_MAX, clock)
    }

    /// [Self::in_memory] of at most `bytes_max`, such as for the live values of the open panels (REC-25).
    ///
    /// # Errors
    ///
    /// As [Self::in_memory], also for a `bytes_max` below eventfull's least.
    pub fn in_memory_up_to(bytes_max: Count<Byte, u64>, clock: SessionClock) -> Result<Self, CaptureError> {
        let bound = MemoryBound::dropping(bytes_max.get());
        // Nothing of a store in memory outlives the process, so its ids and wall times need not be unique.
        Self::on(Store::memory(StoreOptions::deterministic(), bound)?, Actor { id: APP, session: 0 }, clock, None)
    }

    /// A store in memory for a session, its runs on `clock` and its calls made in session `session` of the app's actor.
    /// It holds at most `bytes_max`; then, unless it `drops`, it refuses data until it spills ([Self::spill]). One
    /// that `drops` lets its oldest pieces go instead, counted in [Held::dropped] and read as evicted holes; once
    /// spilled it keeps every piece. Its ids and wall times are unique, as its data may outlive the process.
    ///
    /// # Errors
    ///
    /// [CaptureError] when the store or the clock cannot be made, such as a `bytes_max` below eventfull's least.
    pub fn kept(bytes_max: Count<Byte, u64>, drops: bool, session: u64, clock: SessionClock) -> Result<Self, CaptureError> {
        let actor = Actor { id: APP, session };
        let store = Store::memory(kept_options(actor), kept_bound(bytes_max, drops))?;
        Ok(Self::on(store, actor, clock, None)?.keeping(bytes_max, drops))
    }

    /// These captures, told what their store in memory was bounded by.
    fn keeping(mut self, bytes_max: Count<Byte, u64>, drops: bool) -> Self {
        self.memory_max = Some(bytes_max);
        self.drops = drops;
        self
    }

    /// A store of [Self::kept] that drops its oldest pieces at its most.
    pub fn drops(&self) -> bool {
        self.drops
    }

    /// The most a store of [Self::kept] holds in memory; `None` for any other.
    pub fn memory_max(&self) -> Option<Count<Byte, u64>> {
        self.memory_max
    }

    /// Moves a store of [Self::kept] to a new project file `file` while its runs go on being written; it writes
    /// there from then on, and `file` opens as the project ([Self::open]). A store spilled before renames the file
    /// it spilled to last to `file`; where the rename is refused (another file system) it copies it, and the old
    /// file stays for the caller to remove. A store that drops keeps every piece once spilled; what it dropped before
    /// stays evicted holes in `file`.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] for a store of a file, a `file` that exists, or a copy that fails: one before the store
    /// moved removes `file` again and leaves the store as it was.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn spill(&self, file: &Path) -> Result<(), CaptureError> {
        self.store.spill(file)?;
        Ok(())
    }

    /// The project file a store of [Self::kept] spilled to last; `None` while it lies in memory alone, or for a store
    /// of a file.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn spilled_to(&self) -> Option<PathBuf> {
        self.store.spilled_to()
    }

    /// What a store in memory holds in memory now; `None` for a store of a file.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the memory cannot be counted.
    pub fn held(&self) -> Option<Result<Held, CaptureError>> {
        let held = match self.store.memory_held()? {
            Ok(held) => held,
            Err(error) => return Some(Err(error.into())),
        };
        Some(Ok(Held {
            bytes: Count::new(held.bytes),
            dropped: Count::new(held.dropped_bytes),
            full: held.full,
        }))
    }

    /// The project file at `path`, opened to write or made when missing, its calls made in session `session` of the
    /// app's actor and its runs on `clock`. Refused while another writer holds the file.
    ///
    /// The runs of earlier sessions are placed on `clock` ([Self::placement]); those of a project saved before each
    /// session had its own clock by the file's last change ([sw_session_clock::is_estimated]).
    ///
    /// # Errors
    ///
    /// [CaptureError] when the file cannot be opened or made, the clock cannot be made, or the clocks not anchored.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(path: &Path, session: u64, clock: SessionClock) -> Result<Self, CaptureError> {
        let actor = Actor { id: APP, session };
        let changed = file_time(path);
        Self::on(Store::open(path, StoreOptions::new(ProjectOptions::new(actor, PRODUCER)))?, actor, clock, changed)
    }

    /// The project file at `path`, opened to read while another process writes it: no lock taken, every write
    /// refused, and the file followed as it grows. Its runs are placed on `clock` as [Self::open] places them.
    ///
    /// # Errors
    ///
    /// [CaptureError] when the file cannot be read, the clock cannot be made, or the clocks not anchored.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_read(path: &Path, session: u64, clock: SessionClock) -> Result<Self, CaptureError> {
        Self::read_by(path, session, clock, eventfull_store::Follow::default())
    }

    /// The project that `files` show at `path`, such as one of another PC, opened to read and followed as [Self::open_read]
    /// does. It waits for what `files` have to fetch.
    ///
    /// # Errors
    ///
    /// As [Self::open_read].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_read_from(
        files: Arc<dyn eventfull_store::StoreFiles>,
        path: &Path,
        session: u64,
        clock: SessionClock,
    ) -> Result<Self, CaptureError> {
        let actor = Actor { id: APP, session };
        let options = StoreOptions { files, ..StoreOptions::new(ProjectOptions::new(actor, PRODUCER)) };
        let store = Store::open_read(path, options, eventfull_store::Follow::default())?;
        let placement = sw_session_clock::place_read(&store, clock, None)?;
        Self::placed(store, actor, clock, placement)
    }

    /// The project file at `path`, opened to read as it is now: as [Self::open_read], but no thread watches it grow
    /// (SCR-11).
    ///
    /// # Errors
    ///
    /// As [Self::open_read].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_still(path: &Path, clock: SessionClock) -> Result<Self, CaptureError> {
        Self::read_by(path, 0, clock, eventfull_store::Follow::OnRefresh)
    }

    /// The project file at `path`, opened to read and followed as `follow` says.
    #[cfg(not(target_arch = "wasm32"))]
    fn read_by(path: &Path, session: u64, clock: SessionClock, follow: eventfull_store::Follow) -> Result<Self, CaptureError> {
        let actor = Actor { id: APP, session };
        let changed = file_time(path);
        let options = StoreOptions::new(ProjectOptions::new(actor, PRODUCER));
        let store = Store::open_read(path, options, follow)?;
        let placement = sw_session_clock::place_read(&store, clock, changed)?;
        Self::placed(store, actor, clock, placement)
    }

    /// Copies the project to a new file at `to`, its stream files with it, and opens the copy to write as
    /// [Self::open] does. This store is left as it was.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] for a store in memory, a file at `to`, a run still written, or a copy that fails: a
    /// refused copy leaves nothing at `to`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn transfer(&self, to: &Path, session: u64) -> Result<Self, CaptureError> {
        self.store.transfer(to)?;
        Self::open(to, session, self.session)
    }

    /// Ends the project file's piece being written, so that what the store holds reads whole from the file.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the piece cannot be written.
    pub fn seal(&self) -> Result<(), CaptureError> {
        self.store.cut()?;
        Ok(())
    }

    /// How far the sources written now are behind what is drawn of them (REC-26).
    pub fn delays(&self) -> &sw_delay::Delays {
        &self.delays
    }

    /// Who makes the store's own calls: the app, in this session.
    pub fn actor(&self) -> Actor {
        self.actor
    }

    /// `store` on `session`'s clock, its own calls made by `actor`; `changed` is when its file last changed.
    fn on(store: Store, actor: Actor, session: SessionClock, changed: Option<Tick>) -> Result<Self, CaptureError> {
        let placement = sw_session_clock::place(&store, session, changed)?;
        Self::placed(store, actor, session, placement)
    }

    /// The captures over `store`, its runs placed on the session's clock by `placement`.
    fn placed(store: Store, actor: Actor, session: SessionClock, placement: Placement) -> Result<Self, CaptureError> {
        let clock = session.clock().map_err(CaptureError::Clock)?;
        let wall = sw_session_clock::wall().map_err(CaptureError::Clock)?;
        let placement = Arc::new(RwLock::new(Arc::new(placement)));
        Ok(Self {
            lanes: lanes::Lanes::of(&store),
            store: Arc::new(store),
            session,
            clock,
            wall,
            placement,
            actor,
            memory_max: None,
            drops: false,
            bundles: vec![Carried::of(&sw_items::ITEMS)],
            delays: sw_delay::Delays::default(),
            keeps: sw_keeps::Keeps::default(),
            unfinished: finish::Unfinished::default(),
            keeps_back: false,
        })
    }

    /// These captures, each run they begin carrying `bundle` beside that of the app's own items (PLAT-77): the API
    /// bundle of item crate `krate`, of API hash `hash`. An events track of the crate's items names the bundle, so a
    /// reader knows their fields without the crate. A crate carried already keeps its first bundle.
    #[must_use]
    pub fn carrying(mut self, krate: FullVersion<'_>, hash: &[u8], bundle: &[u8]) -> Self {
        let krate = krate.make_owned();
        if self.bundles.iter().all(|carried| carried.krate != krate) {
            self.bundles.push(Carried { krate, hash: hash.to_vec(), bundle: bundle.to_vec() });
        }
        self
    }

    /// The session's clock and its anchor in UTC.
    pub fn session(&self) -> SessionClock {
        self.session
    }

    /// Where the clocks of the project's runs sit on the session's now: as of the open, then of each file run placed
    /// ([Self::place_file]). It knows the clocks of every run begun until now.
    pub fn placement(&self) -> Arc<Placement> {
        let held = Arc::clone(&self.placement.read().unwrap_or_else(PoisonError::into_inner));
        let names = self.store.clock_names();
        if held.is_named_by(&names) {
            return held;
        }
        let mut placement = self.placement.write().unwrap_or_else(PoisonError::into_inner);
        *placement = Arc::new(placement.renamed(names));
        Arc::clone(&placement)
    }

    /// Where `run` sits on the session's clock: the session's own runs where they count; `None` for a run with no track
    /// on a placed clock.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the run's definitions cannot be read.
    pub fn place_of(&self, run: RunId) -> Result<Option<RunPlace>, CaptureError> {
        let described = self.store.described(run)?;
        // what a run describes holds the clocks of the runs before it too: its tracks name its own
        let counted = described.tracks.values().filter_map(|def| described.clocks.get(&def.clock.0.0));
        let mut keys = counted.map(Clock::key).filter(|key| *key != WALL_CLOCK);
        let (placement, names) = (self.placement(), self.store.clock_names());
        Ok(keys.find_map(|key| {
            let clock = names.name(run, key);
            Some(RunPlace { clock, at: placement.place(clock)? })
        }))
    }

    /// Tick `tick` of clock `clock` in session time of this store, through its clock graph; `None` without a path.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the graph cannot be read.
    pub fn on_session(&self, (clock, tick): (ClockKey, Tick)) -> Result<Option<Tick>, CaptureError> {
        let graph = self.store.clock_graph()?;
        let on = graph.convert(At::new(clock, tick), self.session.key(), Rounding::NearestEven);
        Ok(on.ok().map(|on| on.mapped.at.tick))
    }

    /// Closes this store of a project kept as a folder of pieces, saved by 0.28 and earlier, and joins the folder into the
    /// new project file `to`, which reads every run as the folder did. The folder stays as it was; the project opens from
    /// `to` ([Self::open]). A `to` beside the folder under the same name, once the folder is gone, keeps its folder of
    /// files.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] for a store not of a folder, one open to read, or with a run of its own still open: the
    /// store stays open. A join that fails closes the store and leaves nothing at `to`.
    pub fn join_into(&self, to: &std::path::Path) -> Result<(), CaptureError> {
        Ok(self.store().join_into(to)?)
    }

    /// The store, for readers and the timeline.
    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    /// The session's clock: one tick a nanosecond of session time.
    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// The session's clock as the project keeps it in a comment or a marker: with a run that defines it, once one does.
    pub fn saved_clock(&self) -> eventfull_core::ClockRef {
        self.store.clock_names().saved(self.session.key())
    }

    /// These captures, on which each run that begins stays off the timeline until a put shows it, and then shows the tracks
    /// of its puts alone. Otherwise a run shows every track it holds while it is written.
    #[must_use]
    pub fn keeping_back(&self) -> Self {
        Self { keeps_back: true, ..self.clone() }
    }

    /// Begins a run, told from the session's other runs by `nonce`.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the run, such as one of the same nonce.
    pub fn begin(&self, nonce: u64) -> Result<Capture, CaptureError> {
        self.begin_holding(nonce, None)
    }

    /// [Self::begin], the run's record holding `application`: what the application keeps with the run, such as what a
    /// file read onto it said of itself (FILE-6).
    ///
    /// # Errors
    ///
    /// As [Self::begin].
    pub fn begin_holding(&self, nonce: u64, application: Option<TypedItemOwned>) -> Result<Capture, CaptureError> {
        self.begin_with(nonce, &record(application))
    }

    /// [Self::begin] of a run computed from `tracks` of run `input`, which its record names.
    ///
    /// # Errors
    ///
    /// As [Self::begin], and when `input` does not read.
    pub fn begin_from(&self, nonce: u64, (input, tracks): (RunId, &[TrackId])) -> Result<Capture, CaptureError> {
        let described = self.store.described(input)?;
        let identity = |track: &TrackId| {
            let def = described.track_by_id(*track)?;
            let dimensions = def.dimensions.iter().map(|dimension| (dimension.name.clone(), dimension.value.clone()));
            TrackIdentityOwned::new(def.key.0, dimensions)
        };
        let tracks = tracks.iter().filter_map(identity).map(|identity| TrackReadOwned { identity, range: None });
        let read = InputReadOwned { run: input, tracks: tracks.collect(), last_close: None };
        self.begin_with(nonce, &RunRecordOwned { inputs: vec![read], ..record(None) })
    }

    fn begin_with(&self, nonce: u64, record: &RunRecordOwned) -> Result<Capture, CaptureError> {
        let mut writer = self.store.begin_run(record, self.run_options(nonce))?;
        let clock = writer.add_clock(&self.clock)?;
        writer.add_clock(&self.wall)?;
        writer.add_map(&self.session.anchor())?;
        let ticks_per_second = self.clock.ticks_per_second().expect("the session's clock counts nanoseconds");
        Ok(Capture {
            writer,
            clock,
            ticks_per_second,
            bundles: self.hashes(),
            store: Arc::downgrade(&self.store),
            keeps: self.keeps.clone(),
            ruled: Vec::new(),
            unfinished: self.unfinished.clone(),
        })
    }

    /// The options of a run told by `nonce`, carrying the bundles: for a run another crate begins in the store.
    pub fn run_options(&self, nonce: u64) -> RunOptions {
        let bundles = self.bundles.iter().map(|carried| (carried.hash.clone(), carried.bundle.clone())).collect();
        RunOptions {
            nonce,
            bundles,
            kept_back: self.keeps_back,
            ..RunOptions::deterministic()
        }
    }

    /// The API hash of each item crate's carried bundle, as a run's tracks name it.
    fn hashes(&self) -> Vec<(FullVersionOwned, Vec<u8>)> {
        self.bundles.iter().map(|carried| (carried.krate.clone(), carried.hash.clone())).collect()
    }

    /// Names `actor` in the store, so items and lanes show its name.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the call.
    pub fn define_actor(&self, actor: ActorDefOwned) -> Result<(), CaptureError> {
        self.store.call(CallOwned::DefineActor(actor))?;
        Ok(())
    }
}

/// The options of a store kept in memory, its calls made by `actor`.
fn kept_options(actor: Actor) -> StoreOptions {
    let mut options = StoreOptions::new(ProjectOptions::new(actor, PRODUCER));
    // A piece's summaries are read once it is cut: cut as a store that drops does, not at an eighth of the bound.
    // Small pieces serve memory alone: a spilled project is one piece in its file, as one opened on disk.
    options.project.memory_cut_bytes = Some(Bytes::new(MEMORY_PIECE_BYTES_MAX));
    options
}

/// The bound of a store kept in memory: at most `bytes_max`, where it `drops` its oldest pieces or refuses data.
fn kept_bound(bytes_max: Count<Byte, u64>, drops: bool) -> MemoryBound {
    if drops {
        MemoryBound::dropping(bytes_max.get())
    } else {
        MemoryBound::keeping(bytes_max.get(), bytes_max.get())
    }
}

/// When the file at `path` last changed, on [WALL_CLOCK]; `None` for a file that is not there or tells no time.
#[cfg(not(target_arch = "wasm32"))]
fn file_time(path: &Path) -> Option<Tick> {
    let modified = std::fs::metadata(path).and_then(|meta| meta.modified()).ok()?;
    let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(Tick(i64::try_from(since.as_nanos()).ok()?))
}

/// The record of a run that a caller fills, such as a table: made by Scopewright of this version.
pub fn run_record() -> RunRecordOwned {
    record(None)
}

/// The record of a run of a session: Scopewright of this version, holding `application`.
pub fn record(application: Option<TypedItemOwned>) -> RunRecordOwned {
    let version = VersionOwned::new(
        env!("CARGO_PKG_VERSION_MAJOR").parse().unwrap_or(0),
        env!("CARGO_PKG_VERSION_MINOR").parse().unwrap_or(0),
        env!("CARGO_PKG_VERSION_PATCH").parse().unwrap_or(0),
    );
    RunRecordOwned {
        producer: ProducerOwned {
            id: PRODUCER.into(),
            version: FullVersionOwned::new(PRODUCER.into(), version),
            git_sha: String::new(),
        },
        settings: None,
        inputs: Vec::new(),
        covers: None,
        covers_parts: Vec::new(),
        application,
        aliases: Vec::new(),
    }
}

/// One run being written.
pub struct Capture {
    writer: StoreWriter,
    clock: u32,
    /// Ticks a second of the run's clock, the host clock.
    ticks_per_second: Ratio64,
    /// The API hash of the bundle the run carries for each item crate.
    bundles: Vec<(FullVersionOwned, Vec<u8>)>,
    /// The store it is written into, whose keep rules its tracks are under.
    store: Weak<Store>,
    keeps: sw_keeps::Keeps,
    /// The tracks in pieces of their own: those that hold their newest part in memory only.
    ruled: Vec<TrackId>,
    /// Takes the run once it ended and the disk has not got all of it.
    unfinished: finish::Unfinished,
}

impl Capture {
    /// The run's id.
    pub fn id(&self) -> RunId {
        self.writer.id()
    }

    /// Has the run carry the definitions of `items`, for a track of its types added next. A crate carried already keeps
    /// its first bundle.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store cannot write them.
    pub fn carry(&mut self, items: &ItemCrate) -> Result<(), CaptureError> {
        let krate = items.version.make_owned();
        if self.bundles.iter().all(|(carried, _)| *carried != krate) {
            self.writer.add_bundle(items.hash, items.bundle)?;
            self.bundles.push((krate, items.hash.to_vec()));
        }
        Ok(())
    }

    /// Adds an events track of `shape`, placed as `hints` say. Returns its id and its writer.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the track, such as one of the same label and dimensions.
    pub fn add_events(&mut self, shape: &EventsTrack<'_>, hints: TrackHints) -> Result<(TrackId, EventsWriter), CaptureError> {
        self.add_repeating(shape, TrackRepeat::Stream, hints)
    }

    /// Adds a track of `shape` whose items are values, each held until the next: written as instants, whatever
    /// [EventsTrack::spans] says. [EventsWriter::gap_from] says where one is no longer known.
    ///
    /// # Errors
    ///
    /// As [Self::add_events].
    pub fn add_held(&mut self, shape: &EventsTrack<'_>, hints: TrackHints) -> Result<(TrackId, EventsWriter), CaptureError> {
        self.add_repeating(&EventsTrack { spans: false, ..*shape }, TrackRepeat::STATE, hints)
    }

    /// Adds an events track of `shape` whose items repeat as `repeat` says.
    fn add_repeating(
        &mut self,
        shape: &EventsTrack<'_>,
        repeat: TrackRepeat,
        hints: TrackHints,
    ) -> Result<(TrackId, EventsWriter), CaptureError> {
        let carried = self.bundles.iter().find(|(krate, _)| *krate == shape.item_crate.make_owned());
        let bundle = carried.map_or(&[][..], |(_, hash)| hash.as_slice());
        let def = shape.def((self.writer.next_track_number()?, self.clock), repeat, bundle);
        let id = describe::track_def_id(&def);
        self.writer.hint(id, hints)?;
        let events = self.add_ruled(&def)?;
        Ok((id, events))
    }

    /// Adds the events track `def`: one with a keep rule in pieces of its own, which the rule lets go of.
    fn add_ruled(&mut self, def: &TrackDefOwned) -> Result<EventsWriter, CaptureError> {
        if !self.has_rule(def) {
            return Ok(self.writer.add_events_track(def)?);
        }
        let options = EventsOptions { chain: EventsChain::Pieces, ..EventsOptions::default() };
        let events = self.writer.add_events_track_with(def, options)?;
        self.keep_by_rule(def)?;
        Ok(events)
    }

    /// Adds a series track of `shape` whose first sample stands at `first`, placed as `hints` say, its samples in a
    /// stream of their own. Returns its id and its writer.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the track: one of the same label and dimensions, or a shape it
    /// cannot keep.
    pub fn add_series(&mut self, shape: &SeriesTrack<'_>, first: Tick, hints: TrackHints) -> Result<(TrackId, SeriesWriter), CaptureError> {
        let def = shape.def(self.writer.next_track_number()?, self.clock, self.ticks_per_second);
        let id = describe::track_def_id(&def);
        self.writer.hint(id, hints)?;
        let is_ruled = self.has_rule(&def);
        let chain = if is_ruled { SeriesChain::Pieces } else { SeriesChain::Own };
        let series = self.writer.add_series_track(&def, first, None, chain)?;
        if is_ruled {
            self.keep_by_rule(&def)?;
        }
        Ok((id, series))
    }

    /// Adds a bank of signals of `shape`, which begins at `first`, placed as `hints` say, its changes written as `options` say.
    /// Returns its id and its writer.
    ///
    /// # Errors
    ///
    /// As [Self::add_series].
    pub fn add_bank(
        &mut self,
        shape: &sw_track_defs::BankTrack<'_>,
        (first, options): (Tick, BankOptions),
        hints: TrackHints,
    ) -> Result<(TrackId, BankWriter), CaptureError> {
        let def = shape.def((self.writer.next_track_number()?, self.clock));
        let id = describe::track_def_id(&def);
        self.writer.hint(id, hints)?;
        let bank = self.writer.add_bank_track(&def, first, options)?;
        Ok((id, bank))
    }

    /// Ends the run complete: what it wrote stays, and the store reads it from the project from then on. What a track under a
    /// keep rule holds in memory only is written now. Where the disk refuses it, the run waits with the store and loses nothing:
    /// [Captures::unwritten] tells of it, and [Captures::finish] tries again.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store cannot seal what the run held.
    pub fn close(self) -> Result<(), CaptureError> {
        self.close_as(CloseAs::Closed)
    }

    /// Adds the track of the device stream `source`, with the device's API and the device it comes from where `source`
    /// tells them (TL-274).
    /// Returns its id and its writer; a track the run has already goes on, its device the one given last.
    ///
    /// # Errors
    ///
    /// [CaptureError::Device] when the device's API does not tell the track. [CaptureError::Store] when the store
    /// refuses it or its device, or something writes it already.
    pub fn add_device(&mut self, source: &DeviceSource) -> Result<(TrackId, EventsWriter), CaptureError> {
        // a device joins a run already begun, so its API is added here, before the track that names it (PLAT-77)
        let (hash, bundle) = source.bundle().map_err(CaptureError::Device)?;
        self.writer.add_bundle(&hash, &bundle)?;
        let def = source.def(self.writer.next_track_number()?, self.clock, &hash).map_err(CaptureError::Device)?;
        let id = describe::track_def_id(&def);
        let parked = self.writer.track_number(id).and_then(|number| self.writer.events(number));
        let events = match parked {
            Some(events) => events,
            None => self.add_ruled(&def)?,
        };
        if let Some(origin) = &source.origin {
            self.writer.origin(id, &origin.rows())?;
        }
        Ok((id, events))
    }

    /// The run's writer and the number of its clock: for a track another crate shapes.
    pub fn writer(&mut self) -> (&mut StoreWriter, ClockNum) {
        (&mut self.writer, ClockNum::new(self.clock))
    }

    /// Makes final what the tracks hold that no writer is held of: their items keep their ordinals from then on.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store cannot write it.
    pub fn seal(&self) -> Result<(), CaptureError> {
        Ok(self.writer.seal_all()?)
    }

    /// Ends the run for `why` before it was complete: what it wrote stays, and nothing more is written.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store cannot seal what the run held.
    pub fn abort(self, why: &str) -> Result<(), CaptureError> {
        self.close_as(CloseAs::Aborted { why })
    }

    /// The run as its readers in this process see it now: sealed chunks and open items.
    pub fn snapshot(&self) -> eventfull_store::RunSnapshot {
        self.writer.live().snapshot()
    }
}
