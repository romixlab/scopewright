//! A capture: the eventfull run, its tracks, and the writers that turn device streams and observed properties into
//! items.
//!
//! [Captures] is the session's eventfull [Store] on the session's own clock ([SessionClock]): in memory, kept whole
//! and spilled to a folder on disk ([Captures::kept], [Captures::spill]), or, natively, in a project file
//! ([Captures::open], [Captures::transfer]). [Capture] is one run being written, to which a track is added at any
//! time: one of the session's own items ([Capture::add_events]), a device stream's ([Capture::add_device]), or
//! samples on a fixed grid, such as a sound file's ([Capture::add_series]).
//! [Recorder] writes the items of the streams of a recording on their tracks. [Bursts] finds the bursts of a series
//! track as an events track of a run of its own (TL-15).

mod batched;
mod bursts;
mod clocks;
mod compare;
mod device;
mod head;
mod rate;
mod read;
mod record;
mod recorded;
mod series;
mod shown;
mod signal;
mod stamp;
mod value;

use eventfull_core::{
    ActorId, Ends, EventsDef, ItemsOwned, ProducerOwned, RunId, RunRecordOwned, TrackId, TrackKindOwned, TypeRefOwned, WireVersion,
};
use eventfull_store::{
    CloseAs, EventsWriter, MEMORY_PIECE_BYTES_MAX, MemoryBound, RunOptions, SeriesChain, SeriesWriter, Store, StoreError, StoreOptions,
    StoreWriter, describe,
};
use eventfull_time::{Clock, ClockError};
use std::sync::Arc;
use ww_si::Count;
use ww_si::exact_units::{Bytes, Ratio64};
use ww_si::units::Byte;
use ww_tape::{ClockNum, DimensionOwned, Segment, TrackDefOwned, TrackNum, TrackRepeat};
use ww_version::{FullVersion, FullVersionOwned, VersionOwned};
#[cfg(not(target_arch = "wasm32"))]
use {
    eventfull_store::ProjectOptions,
    std::path::{Path, PathBuf},
};

pub use batched::TimedEntries;
pub use bursts::{BURST_CRATE, BURST_PATH, Burst, Bursts, BurstsFound, BurstsRead, BurstsSettings, Db, Hysteresis};
pub use clocks::{Placement, RunPlace, SessionClock, WALL_CLOCK, is_estimated};
pub use compare::{FIT_PAIRS_MAX, MEMBER_CLOCKS_MAX, Member, MemberClock};
pub use device::{DEVICE_DIMENSION, DeviceSource, DeviceTrackError, END_ESTIMATED, End, Extent, TrackShape};
pub use eventfull_bursts::Error as BurstsError;
pub use eventfull_core::{Actor, ActorDefOwned, ActorKind, CallOwned, TrackHints};
pub use eventfull_rate::{Error as RateError, FieldError as RateFieldError};
pub use eventfull_store;
pub use eventfull_time::{ClockKey, Tick, TickSpan, Ticks};
pub use rate::{Rate, RateFilter, RateFound, RateRead, RateSettings};
pub use read::{ALL_TIME, Grown, PlacedItem, ReadError, TrackReader};
pub use record::{Input, Items, Now, OpenStream, Recorder, RecorderTask};
pub use series::SeriesTrack;
pub use signal::{Signal, length_of};
pub use sw_clock::DeviceClock;
pub use value::{END_ESTIMATED_TEXT, END_FIELD, ItemDecoder, ItemField, ItemValue, hex};

/// Most bytes a store of [Captures::in_memory] holds; past it the oldest pieces of every run go.
pub const STORE_MAX: Count<Byte, u64> = Count::new(256 << 20);
/// The key of the host clock every session counted before each had its own ([SessionClock]): the runs of a project
/// saved before are on it.
pub const HOST_CLOCK: ClockKey = ClockKey(0x5357_486f_7374);
/// The actor of the store's own calls: the app, apart from every person and agent.
pub(crate) const APP: ActorId = ActorId(0);
/// The root of the keys of the session's own tracks ([Capture::add_events]).
const TRACK_KEY_ROOT: u64 = 0x5357_5472_6163_6b73;
/// The producer every run of a session names.
const PRODUCER: &str = "scopewright";

/// A capture could not be made or written.
#[derive(Debug)]
pub enum CaptureError {
    /// The store refused.
    Store(StoreError),
    /// The host clock could not be made.
    Clock(ClockError),
    /// A device stream has no track.
    Device(DeviceTrackError),
}

impl core::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            CaptureError::Store(_) => f.write_str("the capture store refused"),
            CaptureError::Clock(_) => f.write_str("the host clock could not be made"),
            CaptureError::Device(_) => f.write_str("a device stream has no track"),
        }
    }
}

impl core::error::Error for CaptureError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            CaptureError::Store(e) => Some(e),
            CaptureError::Clock(e) => Some(e),
            CaptureError::Device(e) => Some(e),
        }
    }
}

impl CaptureError {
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
    /// It holds more than the bytes past which it spills ([Captures::kept]).
    pub over_spill: bool,
    /// It holds its most: data is refused until it spills.
    pub full: bool,
}

/// The session's captures: one eventfull store, its runs on the session's clock.
#[derive(Clone)]
pub struct Captures {
    store: Arc<Store>,
    session: SessionClock,
    clock: Clock,
    wall: Clock,
    /// Where the clocks of the project's runs sit on the session's, as of the open.
    placement: Arc<Placement>,
    /// Who makes the store's own calls: the app, in this session.
    actor: Actor,
    /// The most a store of [Self::kept] holds in memory; `None` for any other.
    memory_max: Option<Count<Byte, u64>>,
}

impl Captures {
    /// A store in memory of at most [STORE_MAX], its runs on `clock`, its oldest pieces dropped past it: for what
    /// nobody keeps.
    ///
    /// # Errors
    ///
    /// [CaptureError] when the store or the clock cannot be made.
    pub fn in_memory(clock: SessionClock) -> Result<Self, CaptureError> {
        let bound = MemoryBound::dropping(STORE_MAX.get());
        // Nothing of a store in memory outlives the process, so its ids and wall times need not be unique.
        Self::on(Store::memory(StoreOptions::deterministic(), bound)?, Actor { id: APP, session: 0 }, clock, None)
    }

    /// A store in memory that drops nothing, its runs on `clock` and its calls made in session `session` of the app's
    /// actor. It holds at
    /// most `bytes_max`, then refuses data until it spills ([Self::spill]); past `spill_bytes` it shows as
    /// [Held::over_spill]. Natively its ids and wall times are unique, as its data may outlive the process.
    ///
    /// # Errors
    ///
    /// [CaptureError] when the store or the clock cannot be made, such as a `bytes_max` below eventfull's least.
    pub fn kept(
        bytes_max: Count<Byte, u64>,
        spill_bytes: Count<Byte, u64>,
        session: u64,
        clock: SessionClock,
    ) -> Result<Self, CaptureError> {
        let actor = Actor { id: APP, session };
        let bound = MemoryBound::keeping(bytes_max.get(), spill_bytes.get().min(bytes_max.get()));
        #[cfg(not(target_arch = "wasm32"))]
        let mut options = StoreOptions::new(ProjectOptions::new(actor, PRODUCER));
        // The browser has no disk to spill to, and no wall clock the store reads.
        #[cfg(target_arch = "wasm32")]
        let mut options = StoreOptions::deterministic();
        // A piece's summaries are read once it is cut: cut as a store that drops does, not at an eighth of the bound.
        options.project.cut.bytes = Bytes::new(MEMORY_PIECE_BYTES_MAX);
        let mut kept = Self::on(Store::memory(options, bound)?, actor, clock, None)?;
        kept.memory_max = Some(bytes_max);
        Ok(kept)
    }

    /// The most a store of [Self::kept] holds in memory; `None` for any other.
    pub fn memory_max(&self) -> Option<Count<Byte, u64>> {
        self.memory_max
    }

    /// Moves a store of [Self::kept] to a new folder `dir` of piece files while its runs go on being written; it
    /// writes there from then on, and `dir` opens as a project ([Self::open]). A store spilled before copies its
    /// files from the folder it spilled to last, which stays as it was.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] for a store of a file, one that drops its oldest pieces, a `dir` that exists, or a copy
    /// that fails: one before the store moved removes `dir` again and leaves the store as it was.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn spill(&self, dir: &Path) -> Result<(), CaptureError> {
        self.store.spill(dir)?;
        Ok(())
    }

    /// The folder a store of [Self::kept] spilled to last; `None` while it lies in memory alone, or for a store of a
    /// file.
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
            over_spill: held.warned,
            full: held.full,
        }))
    }

    /// The project file at `path`, opened to write or made when missing, its calls made in session `session` of the
    /// app's actor and its runs on `clock`. Refused while another writer holds the file.
    ///
    /// The runs of earlier sessions are placed on `clock` ([Self::placement]); those of a project saved before each
    /// session had its own clock by the file's last change ([is_estimated]).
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
        let actor = Actor { id: APP, session };
        let changed = file_time(path);
        let options = StoreOptions::new(ProjectOptions::new(actor, PRODUCER));
        let store = Store::open_read(path, options, eventfull_store::Follow::default())?;
        let placement = clocks::place_read(&store, clock, changed)?;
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

    /// Who makes the store's own calls: the app, in this session.
    pub fn actor(&self) -> Actor {
        self.actor
    }

    /// `store` on `session`'s clock, its own calls made by `actor`; `changed` is when its file last changed.
    fn on(store: Store, actor: Actor, session: SessionClock, changed: Option<Tick>) -> Result<Self, CaptureError> {
        let placement = clocks::place(&store, session, changed)?;
        Self::placed(store, actor, session, placement)
    }

    /// The captures over `store`, its runs placed on the session's clock by `placement`.
    fn placed(store: Store, actor: Actor, session: SessionClock, placement: Placement) -> Result<Self, CaptureError> {
        let clock = session.clock().map_err(CaptureError::Clock)?;
        let wall = clocks::wall().map_err(CaptureError::Clock)?;
        let placement = Arc::new(placement);
        Ok(Self {
            store: Arc::new(store),
            session,
            clock,
            wall,
            placement,
            actor,
            memory_max: None,
        })
    }

    /// The session's clock and its anchor in UTC.
    pub fn session(&self) -> SessionClock {
        self.session
    }

    /// Where the clocks of the project's runs sit on the session's, as of the open.
    pub fn placement(&self) -> &Placement {
        &self.placement
    }

    /// Where `run` sits on the session's clock: the session's own runs at no shift; `None` for a run with no track
    /// on a placed clock.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the run's definitions cannot be read.
    pub fn place_of(&self, run: RunId) -> Result<Option<RunPlace>, CaptureError> {
        let described = self.store.described(run)?;
        let mut keys = described.clocks.values().map(Clock::key).filter(|key| *key != WALL_CLOCK);
        Ok(keys.find_map(|clock| Some(RunPlace { clock, shift: self.placement.shift(clock)? })))
    }

    /// The store, for readers and the timeline.
    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    /// The session's clock: one tick a nanosecond of session time.
    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// Begins a run, told from the session's other runs by `nonce`.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the run, such as one of the same nonce.
    pub fn begin(&self, nonce: u64) -> Result<Capture, CaptureError> {
        let options = RunOptions { nonce, ..RunOptions::deterministic() };
        let mut writer = self.store.begin_run(&record(), options)?;
        let clock = writer.add_clock(&self.clock)?;
        writer.add_clock(&self.wall)?;
        writer.add_map(&self.session.anchor())?;
        let ticks_per_second = self.clock.ticks_per_second();
        Ok(Capture { writer, clock, ticks_per_second })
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

/// When the file at `path` last changed, on [WALL_CLOCK]; `None` for a file that is not there or tells no time.
#[cfg(not(target_arch = "wasm32"))]
fn file_time(path: &Path) -> Option<Tick> {
    let modified = std::fs::metadata(path).and_then(|meta| meta.modified()).ok()?;
    let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(Tick(i64::try_from(since.as_nanos()).ok()?))
}

/// The record of every run of a session: Scopewright of this version.
fn record() -> RunRecordOwned {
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
        application: None,
        aliases: Vec::new(),
    }
}

/// The shape of an events track: where it sits, what it holds.
#[derive(Clone, Copy, Debug)]
pub struct EventsTrack<'a> {
    /// The track's label, also the first segment of its key.
    pub label: &'a str,
    /// What tells it from the other tracks of its label, in ascending order of name.
    pub dimensions: &'a [(&'a str, &'a str)],
    /// The crate of its item type, with that crate's version.
    pub item_crate: FullVersion<'a>,
    /// The item type's path in that crate.
    pub item_path: &'a str,
    /// The wire version of the item type's crate: a stable line, `w1.0` or later, as the store refuses `w0`.
    pub item_wire: WireVersion,
    /// Spans (start and end) or instants.
    pub spans: bool,
}

impl EventsTrack<'_> {
    fn def(&self, number: u32, clock: u32) -> TrackDefOwned {
        let mut segments = vec![Segment::Name(self.label)];
        segments.extend(self.dimensions.iter().map(|(_, value)| Segment::Name(value)));
        TrackDefOwned {
            number: TrackNum::new(number),
            key: ww_tape::track_key(TRACK_KEY_ROOT, &segments),
            clock: ClockNum::new(clock),
            dimensions: self
                .dimensions
                .iter()
                .map(|(name, value)| DimensionOwned { name: (*name).into(), value: (*value).into() })
                .collect(),
            items: ItemsOwned::ShrinkWrap(TypeRefOwned {
                bundle: Vec::new(),
                krate: self.item_crate.make_owned(),
                path: self.item_path.into(),
                wire: Some(self.item_wire),
            }),
            label: self.label.into(),
            repeat: TrackRepeat::Stream,
            kind: TrackKindOwned::Events(EventsDef {
                ends: if self.spans { Ends::Spans } else { Ends::Instants },
                flags: false,
            }),
            owner: [0; 32],
            relations: Vec::new(),
            defined_twice: false,
        }
    }
}

/// One run being written.
pub struct Capture {
    writer: StoreWriter,
    clock: u32,
    /// Ticks a second of the run's clock, the host clock.
    ticks_per_second: Ratio64,
}

impl Capture {
    /// The run's id.
    pub fn id(&self) -> RunId {
        self.writer.id()
    }

    /// Adds an events track of `shape`, placed as `hints` say. Returns its id and its writer.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the track, such as one of the same label and dimensions.
    pub fn add_events(&mut self, shape: &EventsTrack<'_>, hints: TrackHints) -> Result<(TrackId, EventsWriter), CaptureError> {
        let def = shape.def(self.writer.next_track_number()?, self.clock);
        let id = describe::track_def_id(&def);
        self.writer.hint(id, hints)?;
        let events = self.writer.add_events_track(&def)?;
        Ok((id, events))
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
        let series = self.writer.add_series_track(&def, first, None, SeriesChain::Own)?;
        Ok((id, series))
    }

    /// Ends the run complete: what it wrote stays, and the store reads it from the project from then on.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store cannot seal what the run held.
    pub fn close(mut self) -> Result<(), CaptureError> {
        self.writer.close(CloseAs::Closed)?;
        Ok(())
    }

    /// Adds the track of the device stream `source`. Returns its id and its writer; a track the run has already goes
    /// on.
    ///
    /// # Errors
    ///
    /// [CaptureError::Device] when the device's API does not tell the track. [CaptureError::Store] when the store
    /// refuses it, or something writes it already.
    pub fn add_device(&mut self, source: &DeviceSource) -> Result<(TrackId, EventsWriter), CaptureError> {
        let def = source.def(self.writer.next_track_number()?, self.clock).map_err(CaptureError::Device)?;
        let id = describe::track_def_id(&def);
        let parked = self.writer.track_number(id).and_then(|number| self.writer.events(number));
        let events = match parked {
            Some(events) => events,
            None => self.writer.add_events_track(&def)?,
        };
        Ok((id, events))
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
    pub fn abort(mut self, why: &str) -> Result<(), CaptureError> {
        self.writer.close(CloseAs::Aborted { why })?;
        Ok(())
    }

    /// The run as its readers in this process see it now: sealed chunks and open items.
    pub fn snapshot(&self) -> eventfull_store::RunSnapshot {
        self.writer.live().snapshot()
    }
}
