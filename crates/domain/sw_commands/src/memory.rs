//! A session's data in RAM (PLAT-8).
//!
//! A new session keeps its data in a store in memory that drops nothing ([sw_capture::Captures::kept]). A keeper,
//! one task per session, moves it to a folder of its own under the untitled folder once it holds more than
//! `session.spill_bytes`, or once data sat unsaved for `session.spill_idle` ([crate::spilling]); a recording goes on
//! through it. Without
//! a disk (a session in memory, as on the web, or a spill that failed) only `session.memory_max` bounds it: once the
//! store holds that much it refuses data, the keeper stops the recording, and the session says so in its storage.
//! Nothing is dropped.

use crate::lock::locked;
use crate::marks;
use crate::project::Project;
use crate::state::Session;
use core::future::poll_fn;
use core::task::{Context, Poll, Waker};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::SessionTime;
use sw_capture::eventfull_store::Subscription;
use sw_capture::{CaptureError, Captures, Held, SessionClock};
use sw_session_api::{ChangeKind, KeptOwned, SpillNote, SpillWhy, StorageOwned};
use sw_settings::{Bytes, SessionSettings};
use wire_weaver::call::BoxFuture;
use ww_si::exact_units::prefix::One;
use ww_si::exact_units::units::Second;
use ww_si::{Millis, Nanos, Secs};
#[cfg(not(target_arch = "wasm32"))]
use {sw_session_api::ProjectPathOwned, ww_api::prelude::MaxLen};

/// What the log says of an untitled project that could not be kept at the end of its session.
#[cfg(not(target_arch = "wasm32"))]
const AT_END: &str = "kept at the end of its session";
/// The name of the keeper's task.
const KEEPER: &str = "sw-session-keeper";
/// The least time between two looks of the keeper: a recording changes the store at every item, and a look counts
/// the store's memory under its lock.
const LOOK_GAP: Millis<i64> = Millis::new(200);

/// When a session's data in RAM moves to disk, how much RAM it holds, and how long a spilled untitled project stays
/// to be recovered: the settings `session.*` on this machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Bytes of data in RAM past which a session spills to disk.
    pub spill_bytes: Bytes,
    /// How long data stays unsaved in RAM before the session spills to disk.
    pub spill_idle: Nanos<i64>,
    /// Most bytes a session's store holds in RAM.
    pub memory_max: Bytes,
    /// How long a spilled untitled project stays in the untitled folder before it is removed unopened (PLAT-20).
    pub untitled_keep: Secs<u64>,
}

impl Limits {
    /// The limits `settings` set on a machine of `machine` bytes of RAM, `None` when not known.
    pub fn of(settings: &SessionSettings, machine: Option<Bytes>) -> Self {
        let idle = i64::from(settings.spill_idle.get()).saturating_mul(1_000_000_000);
        let keep = settings
            .untitled_keep
            .convert::<Second, One, u64>()
            .expect("every day count is a whole number of seconds");
        Self {
            spill_bytes: settings.spill_bytes,
            spill_idle: Nanos::new(idle),
            memory_max: settings.memory_max.bytes(machine),
            untitled_keep: keep,
        }
    }

    /// `spill_idle` in whole seconds, as the setting gives it; past `u32::MAX` seconds, that.
    fn idle_secs(&self) -> Secs<u32> {
        let secs = self.spill_idle.get() / 1_000_000_000;
        Secs::new(u32::try_from(secs.max(0)).unwrap_or(u32::MAX))
    }
}

impl Default for Limits {
    /// The default settings on a machine of unknown RAM.
    fn default() -> Self {
        Self::of(&SessionSettings::default(), None)
    }
}

/// A store in memory for a new session with `record` on `clock`, kept whole within `limits`.
///
/// # Errors
///
/// [CaptureError] when the store cannot be made, such as a `memory_max` below eventfull's least.
pub(crate) fn store(limits: &Limits, record: [u8; 16], clock: SessionClock) -> Result<Captures, CaptureError> {
    Captures::kept(limits.memory_max, limits.spill_bytes, app_session(record), clock)
}

/// The session of the app's calls in each store a session with `record` writes: the record's first bytes.
pub(crate) fn app_session(record: [u8; 16]) -> u64 {
    let mut first = [0; 8];
    first.copy_from_slice(&record[..8]);
    u64::from_le_bytes(first)
}

/// Wakes a session's keeper: something changed in the session, or the session ended.
#[derive(Default)]
pub(crate) struct Nudge {
    state: Mutex<Nudged>,
}

#[derive(Default)]
struct Nudged {
    nudged: bool,
    waker: Option<Waker>,
}

impl Nudge {
    /// Wakes the keeper, or tells it at its next wait.
    pub(crate) fn nudge(&self) {
        let mut state = locked(&self.state);
        state.nudged = true;
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }

    /// Ready once nudged since the last time it was.
    fn poll(&self, cx: &Context<'_>) -> Poll<()> {
        let mut state = locked(&self.state);
        if core::mem::take(&mut state.nudged) {
            return Poll::Ready(());
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// Starts the keeper of `session`, which ends with it. A keeper that does not start is logged: the session then
/// spills only through `session.spill`, and keeps recording into a full store until it is stopped.
pub(crate) fn keep(session: &Arc<Session>) {
    let work = keeper(Arc::downgrade(session), Arc::clone(&session.nudge));
    if let Err(error) = session.tasks.spawn(KEEPER, Box::pin(work)) {
        marks::project_failed("kept", &error);
    }
}

/// What the keeper knows between its looks.
#[derive(Default)]
struct Watch {
    /// When the session's data was first seen unsaved, since it was last saved.
    since: Option<SessionTime>,
    /// The store the last spill failed for, by the count of the session's stores: it spills no more by itself.
    failed: Option<u64>,
    /// The store the session told it was full, by the same count.
    told_full: Option<u64>,
}

/// A wait of the keeper until its session's unsaved data comes due, kept across its looks: a wait of the system
/// clock holds a thread to its end.
type Due = Option<(SessionTime, BoxFuture<'static, ()>)>;

/// Looks at `session` at each change of its store and each nudge, and when its unsaved data comes due; see the
/// module. Ends once the session is gone.
async fn keeper(session: Weak<Session>, nudge: Arc<Nudge>) {
    let mut watch = Watch::default();
    let mut news: Option<(u64, Subscription)> = None;
    let mut due: Due = None;
    loop {
        let Some(held) = session.upgrade() else { return };
        let stores = held.stores.load(Ordering::Acquire);
        if news.as_ref().is_none_or(|(of, _)| *of != stores) {
            news = Some((stores, held.tapes().captures().store().subscribe()));
        }
        let (_, subscription) = news.as_mut().expect("subscribed above");
        // From here on a change is news: what the store told before is in this look.
        subscription.take();
        let (at, timed) = match look(&held, stores, &mut watch) {
            Then::Wait { at, timed } => (at, timed),
            Then::Spill(why) => {
                if spill(&held, why).await.is_err() {
                    watch.failed = Some(stores);
                }
                (None, true)
            }
        };
        let clock = held.clock.clone();
        drop(held);
        if !timed {
            due = None;
            wait(subscription, &nudge, &mut due).await;
            continue;
        }
        if due.as_ref().map(|(of, _)| *of) != at {
            due = at.map(|at| (at, clock.sleep_until(at)));
        }
        let looked = clock.now();
        if wait(subscription, &nudge, &mut due).await {
            due = None;
        }
        let next = SessionTime::new(Nanos::new(looked.raw().saturating_add(LOOK_GAP.get().saturating_mul(1_000_000))));
        if clock.now() < next {
            futures_lite::future::or(clock.sleep_until(next), poll_fn(|cx| nudge.poll(cx))).await;
        }
    }
}

/// Waits for a change of the store, a nudge, or `due`; gives whether `due` came.
async fn wait(subscription: &mut Subscription, nudge: &Nudge, due: &mut Due) -> bool {
    let changed = poll_fn(|cx| subscription.poll_changed(cx).map(|_| false));
    let woke = futures_lite::future::or(changed, poll_fn(|cx| nudge.poll(cx).map(|()| false)));
    match due {
        Some((_, sleep)) => {
            futures_lite::future::or(woke, async {
                sleep.await;
                true
            })
            .await
        }
        None => woke.await,
    }
}

/// What the keeper does after a look.
enum Then {
    /// Waits for a change of the store or a nudge, and for `at` when the unsaved data comes due then. Only a session
    /// that can spill reads its clock: one without a disk is `timed` not, and looked at by its changes alone.
    Wait { at: Option<SessionTime>, timed: bool },
    /// Spills the session now, because of this.
    Spill(SpillWhy),
}

/// Whether `session` spills now, as its data came due, and stops its recording once its store is full; see [Then].
fn look(session: &Session, stores: u64, watch: &mut Watch) -> Then {
    let (captures, unsaved) = {
        let tapes = session.tapes();
        (tapes.captures().clone(), tapes.unstored())
    };
    let Some(held) = counted(session, &captures, stores, watch) else {
        return Then::Wait { at: None, timed: false };
    };
    if watch.failed == Some(stores) || !spills(session, &captures) {
        watch.since = None;
        return Then::Wait { at: None, timed: false };
    }
    let now = session.clock.now();
    watch.since = if unsaved { Some(watch.since.unwrap_or(now)) } else { None };
    let limits = *locked(&session.limits);
    let due = watch
        .since
        .map(|since| SessionTime::new(Nanos::new(since.raw().saturating_add(limits.spill_idle.get()))));
    if held.bytes >= limits.spill_bytes {
        return Then::Spill(SpillWhy::Size { spill_bytes: limits.spill_bytes });
    }
    if due.is_some_and(|due| now >= due) {
        return Then::Spill(SpillWhy::Idle { spill_idle: limits.idle_secs() });
    }
    Then::Wait { at: due, timed: true }
}

/// What `session`'s store `captures`, its store `stores` by their count, holds in RAM; `None` for a store of a file or
/// one whose memory cannot be counted. A full store stops the recording, once per store.
fn counted(session: &Session, captures: &Captures, stores: u64, watch: &mut Watch) -> Option<Held> {
    let held = match captures.held()? {
        Ok(held) => held,
        Err(error) => {
            marks::project_failed("counted", &error);
            return None;
        }
    };
    if held.full && watch.told_full != Some(stores) {
        watch.told_full = Some(stores);
        full(session, captures.memory_max());
    }
    Some(held)
}

/// Whether `session`'s store `captures` can spill: it lies in memory alone, and the session has a disk.
fn spills(session: &Session, captures: &Captures) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return locked(&session.project).is_some() && captures.spilled_to().is_none();
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (session, captures);
        false
    }
}

/// Whether `session` can spill to disk now: its store lies in memory alone, and it has a disk.
pub(crate) fn can_spill(session: &Session) -> bool {
    let captures = session.tapes().captures().clone();
    captures.held().is_some() && spills(session, &captures)
}

/// Whether `bytes` more fit `session`'s store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Room {
    /// They fit: in RAM below its limit, or on disk.
    Fits,
    /// They fit only once the session spills to disk.
    Spill,
    /// They do not fit its RAM limit, this many bytes, and it has no disk.
    Full(Bytes),
}

/// Whether `bytes` more fit `session`'s store, with what it holds in RAM now.
pub(crate) fn room_for(session: &Session, bytes: Bytes) -> Room {
    let captures = session.tapes().captures().clone();
    let (Some(held), Some(max)) = (captures.held(), captures.memory_max()) else {
        return Room::Fits;
    };
    #[cfg(not(target_arch = "wasm32"))]
    if captures.spilled_to().is_some() {
        return Room::Fits;
    }
    let held = match held {
        Ok(held) => held.bytes,
        Err(error) => {
            // The store still bounds what it takes, and says so when it is full.
            marks::project_failed("counted", &error);
            return Room::Fits;
        }
    };
    if held.get().saturating_add(unsaved_bytes(&captures)).saturating_add(bytes.get()) <= max.get() {
        Room::Fits
    } else if spills(session, &captures) {
        Room::Spill
    } else {
        Room::Full(max)
    }
}

/// `session`'s store holds `memory_max`: its recording stops, and its callers are told.
fn full(session: &Session, memory_max: Option<Bytes>) {
    marks::memory_full(memory_max.map_or(0, |max| max.get()));
    let now = session.clock.now();
    session.change_tapes(|tapes| tapes.stop_recording(now).is_some());
    session.note(ChangeKind::Storage);
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use crate::spilling::spill;

/// Spills `captures`, the store in RAM of the untitled `project` of a session that ends, to a scratch folder, to be
/// recovered; a spill that fails is logged.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn kept_at_end(project: &mut Project, captures: &Captures) {
    if captures.held().is_none() || captures.spilled_to().is_some() {
        return;
    }
    let folder = match project.spill_folder() {
        Ok(folder) => folder,
        Err(error) => return marks::project_failed(AT_END, &error),
    };
    match captures.spill(&folder) {
        Ok(()) => project.spilled(folder, None),
        Err(error) => marks::project_failed(AT_END, &error),
    }
}

/// No disk in the browser: what a session held ends with it.
#[cfg(target_arch = "wasm32")]
pub(crate) fn kept_at_end(_project: &mut Project, _captures: &Captures) {}

/// No disk in the browser: nothing spills.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn spill(
    _session: &Arc<Session>,
    _why: SpillWhy,
) -> Result<bool, wire_weaver::call::CallError<sw_session_api::SessionError>> {
    Err(wire_weaver::call::Error::unavailable(crate::project::NO_FILES).into())
}

/// Where `session`'s data lies and how much there is; `saved` when its project was opened or saved under a name.
pub(crate) fn storage(session: &Session, saved: bool) -> StorageOwned {
    let captures = session.tapes().captures().clone();
    let held = captures.held().and_then(Result::ok);
    let in_memory = held.map_or(0, |held| held.bytes.get()).saturating_add(unsaved_bytes(&captures));
    let note = locked(&session.project).as_ref().and_then(Project::spill_note);
    let (kept, on_disk) = kept(&captures, saved, note);
    StorageOwned {
        kept: if held.is_none() && !saved { KeptOwned::Saved } else { kept },
        bytes: Bytes::new(in_memory.saturating_add(on_disk)),
        in_memory: Bytes::new(in_memory),
        memory_max: captures.memory_max().unwrap_or(Bytes::new(0)),
        full: held.is_some_and(|held| held.full),
        compared: session.compared.load(Ordering::Acquire),
    }
}

/// Bytes the unsaved runs of `captures` hold in RAM: the derived tracks a save leaves out (TL-230).
fn unsaved_bytes(captures: &Captures) -> u64 {
    match captures.store().unsaved_total() {
        Ok((held, _)) => held,
        Err(error) => {
            marks::project_failed("counted", &error);
            0
        }
    }
}

/// Where the data of `captures` lies, with `note` when spilled, and its bytes on disk; `saved` when its project has a
/// name.
#[cfg(not(target_arch = "wasm32"))]
fn kept(captures: &Captures, saved: bool, note: Option<SpillNote>) -> (KeptOwned, u64) {
    let spilled = captures.spilled_to();
    let disk = spilled.clone().or_else(|| captures.store().path().map(std::path::Path::to_path_buf));
    let on_disk = disk.as_deref().map_or(0, disk_bytes);
    let path = spilled.and_then(|folder| folder.to_str().and_then(|path| MaxLen::new(path.to_owned()).ok()));
    let kept = match path {
        _ if saved => KeptOwned::Saved,
        Some(path) => KeptOwned::Spilled { path: ProjectPathOwned(path), spill: note },
        None => KeptOwned::Memory,
    };
    (kept, on_disk)
}

/// The browser keeps a session in RAM alone.
#[cfg(target_arch = "wasm32")]
fn kept(_captures: &Captures, _saved: bool, _note: Option<SpillNote>) -> (KeptOwned, u64) {
    (KeptOwned::Memory, 0)
}

/// Bytes of the file at `path`, or of the files of the folder at `path` and of its folders; what cannot be read
/// counts nothing.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn disk_bytes(path: &std::path::Path) -> u64 {
    let Ok(meta) = std::fs::metadata(path) else { return 0 };
    if !meta.is_dir() {
        return meta.len();
    }
    let Ok(entries) = std::fs::read_dir(path) else { return 0 };
    entries.flatten().map(|entry| disk_bytes(&entry.path())).fold(0, u64::saturating_add)
}
