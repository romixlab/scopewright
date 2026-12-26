//! A session's data in RAM (PLAT-8).
//!
//! A new session keeps its data in a store in memory ([sw_capture::Captures::kept]) of at most `session.memory_max`.
//! There, as `session.memory_full` says, the store refuses data and a keeper, one task per session, stops the
//! recording; or the store drops its oldest pieces and the recording goes on, what was dropped counted and read as
//! evicted holes (PLAT-39). The keeper forecasts when the store reaches its limit from the rate it filled at lately
//! ([sw_session_host::fill]), and the session tells that within `session.memory_warn`.
//!
//! The keeper moves the store to a folder of its own under the untitled folder once it holds more than
//! `session.spill_bytes`, or once data sat unsaved for `session.spill_idle`, each when set ([crate::spilling]); a
//! recording goes on through it. Both are off by default: `session.project.spill` and Save move it then. A spilled
//! store keeps every piece.

use crate::marks;
use crate::project::Project;
use crate::state::Session;
use core::future::poll_fn;
use core::task::{Context, Poll, Waker};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, Weak};
use sw_adc::tracks::carrying_channels;
use sw_api_types::SessionTime;
use sw_capture::eventfull_store::Subscription;
use sw_capture::{CaptureError, Captures, Held, SessionClock};
use sw_session_api::{AtLimit, ChangeKind, KeptOwned, SpillNote, SpillWhy, StorageOwned};
use sw_session_host::fill::{self, Fill};
use sw_session_host::lock::locked;
use sw_settings::{Bytes, MemoryFull, SessionSettings};
use wire_weaver::call::BoxFuture;
use ww_si::exact_units::Rounding;
use ww_si::exact_units::prefix::One;
use ww_si::exact_units::units::Second;
use ww_si::{Millis, Nanos, Secs};
#[cfg(not(target_arch = "wasm32"))]
use {sw_capture::project_file, sw_session_api::ProjectPathOwned, ww_api::prelude::MaxLen};

/// What the log says of an untitled project that could not be kept at the end of its session.
#[cfg(not(target_arch = "wasm32"))]
const AT_END: &str = "kept at the end of its session";
/// The name of the keeper's task.
const KEEPER: &str = "sw-session-keeper";
/// The least time between two looks of the keeper: a recording changes the store at every item, and a look counts
/// the store's memory under its lock.
const LOOK_GAP: Millis<i64> = Millis::new(200);
/// How often the keeper looks again while it forecasts the limit, also with no change of the store: a recording that
/// stopped lets the forecast fade.
const FORECAST_GAP: Nanos<i64> = Nanos::new(5_000_000_000);

/// When a session's data in RAM moves to disk, how much RAM it holds, and how long a spilled untitled project stays
/// to be recovered: the settings `session.*` on this machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Bytes of data in RAM past which a session spills to disk; `None` spills never by its size.
    pub spill_bytes: Option<Bytes>,
    /// How long data stays unsaved in RAM before the session spills to disk; `None` spills never by that time.
    pub spill_idle: Option<Nanos<i64>>,
    /// Most bytes a session's store holds in RAM.
    pub memory_max: Bytes,
    /// What a new session's store does at `memory_max`.
    pub memory_full: MemoryFull,
    /// How long before `memory_max` is expected a session tells it; 0 never.
    pub memory_warn: Secs<u32>,
    /// Most bytes scripts and agents add to a session, their analyses included (SCR-1).
    pub added_max: Bytes,
    /// How long a spilled untitled project stays in the untitled folder before it is removed unopened (PLAT-20).
    pub untitled_keep: Secs<u64>,
}

impl Limits {
    /// The limits `settings` set on a machine of `machine` bytes of RAM, `None` when not known.
    pub fn of(settings: &SessionSettings, machine: Option<Bytes>) -> Self {
        let idle = settings
            .spill_idle
            .secs()
            .map(|secs| Nanos::new(i64::from(secs.get()).saturating_mul(1_000_000_000)));
        let keep = settings
            .untitled_keep
            .convert::<Second, One, u64>()
            .expect("every day count is a whole number of seconds");
        Self {
            spill_bytes: settings.spill_bytes.bytes(),
            spill_idle: idle,
            memory_max: settings.memory_max.bytes(machine),
            memory_full: settings.memory_full,
            memory_warn: settings.memory_warn,
            added_max: settings.added_max,
            untitled_keep: keep,
        }
    }
}

impl Default for Limits {
    /// The default settings on a machine of unknown RAM.
    fn default() -> Self {
        Self::of(&SessionSettings::default(), None)
    }
}

/// A store in memory for a new session with `record` on `clock`, of at most `limits.memory_max`, that stops or drops
/// there as `limits.memory_full` says. Its runs carry the API of a converter's channels (ADC-1).
///
/// # Errors
///
/// [CaptureError] when the store cannot be made, such as a `memory_max` below eventfull's least.
pub(crate) fn store(limits: &Limits, record: [u8; 16], clock: SessionClock) -> Result<Captures, CaptureError> {
    let drops = limits.memory_full == MemoryFull::DropOldest;
    Captures::kept(limits.memory_max, drops, app_session(record), clock).map(carrying_channels)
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
/// spills only through `session.project.spill`, and keeps recording into a full store until it is stopped.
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
    /// The store the session told it dropped, by the same count.
    told_dropping: Option<u64>,
    /// What the store took in lately, for the forecast, and which store it is by the same count.
    fill: (u64, Fill),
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
    /// Waits for a change of the store or a nudge, and for `at` when the unsaved data comes due then or the forecast
    /// is due a look. Only a session that can spill or forecasts reads its clock: another is `timed` not, and looked
    /// at by its changes alone.
    Wait { at: Option<SessionTime>, timed: bool },
    /// Spills the session now, because of this.
    Spill(SpillWhy),
}

/// Whether `session` spills now, as its data came due, and stops its recording once its store is full; when it
/// reaches its limit; see [Then].
fn look(session: &Session, stores: u64, watch: &mut Watch) -> Then {
    let (captures, unsaved, recording) = {
        let tapes = session.tapes();
        (tapes.captures().clone(), tapes.unstored(), tapes.recording().is_some())
    };
    let Some(held) = counted(session, &captures, stores, watch) else {
        tell_forecast(session, None);
        return Then::Wait { at: None, timed: false };
    };
    let spilling = watch.failed != Some(stores) && spills(session, &captures);
    if !recording {
        // Only a recording fills RAM toward its limit; the clock is read for a spill alone.
        watch.fill = (stores, Fill::default());
        tell_forecast(session, None);
    }
    if !recording && !spilling {
        watch.since = None;
        return Then::Wait { at: None, timed: false };
    }
    let now = session.clock.now();
    let limits = *locked(&session.limits);
    let again = (recording && forecast(session, &captures, (stores, &held), (now, limits.memory_warn), &mut watch.fill)).then(|| {
        let gap = FORECAST_GAP.get();
        SessionTime::new(Nanos::new((now.raw() / gap).saturating_add(1).saturating_mul(gap)))
    });
    if !spilling {
        watch.since = None;
        return Then::Wait { at: again, timed: again.is_some() };
    }
    spill_due(watch, (&limits, &held), (now, unsaved, again))
}

/// Whether a session that can spill, holding `held` under `limits`, spills `now`: past its size, or idle since
/// `watch.since` while `unsaved`; else when to look again, at the forecast `again` or when it comes idle.
fn spill_due(watch: &mut Watch, (limits, held): (&Limits, &Held), (now, unsaved, again): (SessionTime, bool, Option<SessionTime>)) -> Then {
    watch.since = if unsaved { Some(watch.since.unwrap_or(now)) } else { None };
    if let Some(spill_bytes) = limits.spill_bytes
        && held.bytes >= spill_bytes
    {
        return Then::Spill(SpillWhy::Size { spill_bytes });
    }
    let due = limits
        .spill_idle
        .zip(watch.since)
        .map(|(idle, since)| (SessionTime::new(Nanos::new(since.raw().saturating_add(idle.get()))), idle));
    if let Some((at, idle)) = due
        && now >= at
    {
        return Then::Spill(SpillWhy::Idle {
            // in whole seconds, as the setting gives it; past `u32::MAX` seconds, that
            spill_idle: idle.to_saturating::<One, u32>(Rounding::Floor),
        });
    }
    let at = [due.map(|(at, _)| at), again].into_iter().flatten().min();
    Then::Wait { at, timed: true }
}

/// When `session`'s store `captures`, its store `stores` by their count and holding `held`, reaches its limit, with
/// what it took in by `now` noted in `fill`; told within `warn` alone. Whether it forecasts one.
fn forecast(
    session: &Session,
    captures: &Captures,
    (stores, held): (u64, &Held),
    (now, warn): (SessionTime, Secs<u32>),
    fill: &mut (u64, Fill),
) -> bool {
    if fill.0 != stores {
        *fill = (stores, Fill::default());
    }
    fill.1.add(now, Bytes::new(held.bytes.get().saturating_add(held.dropped.get())));
    let ahead = match captures.memory_max() {
        Some(max) if !on_disk(captures) => fill::forecast(&fill.1, held, max, warn),
        _ => None,
    };
    tell_forecast(session, ahead);
    ahead.is_some()
}

/// Keeps `ahead` as `session`'s forecast, and tells its callers when it changed.
fn tell_forecast(session: &Session, ahead: Option<Secs<u32>>) {
    let before = core::mem::replace(&mut *locked(&session.full_in), ahead);
    if before != ahead {
        session.note(ChangeKind::Storage);
    }
}

/// Whether the store `captures` moved to a project file.
pub(crate) fn on_disk(captures: &Captures) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return captures.spilled_to().is_some();
    #[cfg(target_arch = "wasm32")]
    {
        let _ = captures;
        false
    }
}

/// What `session`'s store `captures`, its store `stores` by their count, holds in RAM; `None` for a store of a file or
/// one whose memory cannot be counted. A full store stops the recording, and one that drops is told, once per store.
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
    if held.dropped.get() > 0 && watch.told_dropping != Some(stores) {
        watch.told_dropping = Some(stores);
        marks::memory_dropping(captures.memory_max().map_or(0, |max| max.get()));
        session.note(ChangeKind::Storage);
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
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn can_spill(session: &Session) -> bool {
    let captures = session.tapes().captures().clone();
    captures.held().is_some() && spills(session, &captures)
}

/// Whether `bytes` more fit `session`'s store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Room {
    /// They fit: in RAM below its limit, or on disk; in a store that drops, they fit its limit alone.
    Fits,
    /// They fit only once the session spills to disk.
    Spill,
    /// They do not fit its RAM limit, this many bytes, and it has no disk.
    Full(Bytes),
}

/// Whether `bytes` more fit `session`'s store, with what it holds in RAM now, chunks not sealed yet included; a store
/// that drops makes room by dropping its oldest pieces, so only `bytes` count there.
pub(crate) fn room_for(session: &Session, bytes: Bytes) -> Room {
    let (captures, open) = {
        let tapes = session.tapes();
        // Before the sealed pieces: a chunk sealed between the two counts twice, never not at all.
        (tapes.captures().clone(), tapes.open_bytes())
    };
    let (Some(held), Some(max)) = (captures.held(), captures.memory_max()) else {
        return Room::Fits;
    };
    if on_disk(&captures) {
        return Room::Fits;
    }
    let held = match held {
        Ok(_) if captures.drops() => Bytes::new(0),
        Ok(held) => Bytes::new(held.bytes.get().saturating_add(open.get())),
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
    session.change_tapes(|tapes| tapes.stop_recording_for(now, sw_session::Stopped::MemoryFull).is_some());
    #[cfg(not(target_arch = "wasm32"))]
    sw_recording::sound_take::stop(session);
    session.note(ChangeKind::Storage);
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use crate::spilling::spill;

/// Spills `captures`, the store in RAM of the untitled `project` of a session that ends, to a scratch project file,
/// to be recovered; a spill that fails is logged.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn kept_at_end(project: &mut Project, captures: &Captures) {
    if captures.held().is_none() || captures.spilled_to().is_some() {
        return;
    }
    let file = match project.spill_file() {
        Ok(file) => file,
        Err(error) => return marks::project_failed(AT_END, &error),
    };
    match captures.spill(&file) {
        Ok(()) => project.spilled(file, None),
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
    let (note, on_files) = locked(&session.project)
        .as_ref()
        .map_or((None, KeptOwned::Saved), |project| (project.spill_note(), on_files(project)));
    let full_in = *locked(&session.full_in);
    let (kept, disk) = kept(&captures, saved, note);
    StorageOwned {
        kept: if held.is_none() && !saved { on_files } else { kept },
        bytes: Bytes::new(in_memory.saturating_add(disk)),
        in_memory: Bytes::new(in_memory),
        memory_max: captures.memory_max().unwrap_or(Bytes::new(0)),
        full: held.is_some_and(|held| held.full),
        compared: session.compared.load(Ordering::Acquire),
        at_limit: if captures.drops() { AtLimit::DropOldest } else { AtLimit::Stop },
        dropped: held.map_or(Bytes::new(0), |held| held.dropped),
        full_in: full_in.filter(|_| held.is_some() && !on_disk(&captures)),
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

/// Where the data of the untitled `project` lies when its store writes a file: the scratch file it was opened back
/// from (PLAT-20), else its own file.
#[cfg(not(target_arch = "wasm32"))]
fn on_files(project: &Project) -> KeptOwned {
    let scratch = project.scratch().and_then(|file| file.to_str().and_then(|path| MaxLen::new(path.to_owned()).ok()));
    scratch.map_or(KeptOwned::Saved, |path| KeptOwned::Spilled {
        path: ProjectPathOwned(path),
        spill: project.spill_note(),
    })
}

/// The browser keeps no file.
#[cfg(target_arch = "wasm32")]
fn on_files(_project: &Project) -> KeptOwned {
    KeptOwned::Saved
}

/// Where the data of `captures` lies, with `note` when spilled, and its bytes on disk; `saved` when its project has a
/// name.
#[cfg(not(target_arch = "wasm32"))]
fn kept(captures: &Captures, saved: bool, note: Option<SpillNote>) -> (KeptOwned, u64) {
    let spilled = captures.spilled_to();
    let disk = spilled.clone().or_else(|| captures.store().path().map(std::path::Path::to_path_buf));
    let on_disk = disk.as_deref().map_or(0, project_file::bytes);
    let path = spilled.and_then(|file| file.to_str().and_then(|path| MaxLen::new(path.to_owned()).ok()));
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
