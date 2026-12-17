//! `session.find_bursts`: the bursts of a series track as a job (TL-15), and the named presets of their settings.
//!
//! The command checks the settings and the track and begins the result's run, which shows over its events track at
//! once; then a task of its own reads the input and writes the bursts, the lane growing as they come. A track keeps
//! one result: new settings cancel and drop the one before. The job checks its stop flag between reads; a job whose
//! result was dropped or replaced drops its own run when it stops.
//!
//! A result's run records its input and its settings, so a project saved with it holds them: the list of a store the
//! session has not read yet is made from the bursts runs it shows. The presets come from the app's settings
//! ([crate::Commands::use_bursts_presets]).

use crate::calls::{connection, invalid};
use crate::jobs::{Ended, Stop};
use crate::lock::locked;
use crate::state::Session;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::{LimitError, LookupError, RunId, TrackRef};
use sw_capture::{Bursts, BurstsError, BurstsFound, Captures, Hysteresis};
use sw_session_api::{BURSTS_MAX, BurstsInfo, BurstsPresetOwned, BurstsSettings, ChangeKind, JobId, PRESETS_MAX, SessionError, Thresholds};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::exact_units::{Fixed, Range, prefix::Milli, units::Ratio};

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The phase a bursts job is in while it runs.
const PHASE: &str = "finding";
/// The command a bursts job names.
const PATH: &str = "session.find_bursts";

/// How much of a job is done, in thousandths: 0 to 1000.
type Done = Fixed<Ratio, Milli, u16, Range<0, 1000>>;

/// A bursts result of the session.
pub(crate) struct Entry {
    /// The series track it is of.
    input: TrackRef,
    settings: BurstsSettings,
    /// Its job; `None` for a result found in an opened project.
    job: Option<JobId>,
    /// The result's run and its events track.
    output: TrackRef,
    found: u64,
    captures: Captures,
    /// The job's flag to stop while it runs; `None` once its run is closed, when the run is the list's to drop.
    finding: Option<Stop>,
}

/// The session's bursts results, at most [BURSTS_MAX], one per input track, of the store the session counted last.
#[derive(Default)]
pub(crate) struct List {
    /// Which of the session's stores the entries are of; `None` before the first read.
    store: Option<u64>,
    entries: Vec<Entry>,
}

impl List {
    /// The entries of store `store` of `captures`: those of another store are forgotten, and the results the store
    /// shows are found in it.
    fn of(&mut self, (store, captures): (u64, &Captures)) -> &mut Vec<Entry> {
        if self.store != Some(store) {
            self.store = Some(store);
            self.entries = shown(captures);
        }
        &mut self.entries
    }
}

/// The bursts results `captures` shows, at most [BURSTS_MAX].
fn shown(captures: &Captures) -> Vec<Entry> {
    let store = captures.store();
    let Ok(snapshot) = store.snapshot() else { return Vec::new() };
    let runs: BTreeSet<RunId> = snapshot.layers.values().flatten().map(|layer| layer.run).collect();
    let found = runs.into_iter().filter_map(|run| Some((run, Bursts::of_run(store, run)?)));
    let entries = found.filter_map(|(run, found)| entry_of(captures, run, found));
    entries.take(BURSTS_MAX).collect()
}

/// The entry of `found`, the result of run `run`; `None` for settings the wire cannot say.
fn entry_of(captures: &Captures, run: RunId, found: BurstsFound) -> Option<Entry> {
    Some(Entry {
        input: TrackRef { tape: found.input.0, track: found.input.1 },
        settings: wire(found.settings)?,
        job: None,
        output: TrackRef { tape: run, track: found.track },
        found: found.found,
        captures: captures.clone(),
        finding: None,
    })
}

/// The session's store now: which of its stores it is, and its captures.
fn store_now(session: &Session) -> (u64, Captures) {
    let captures = session.tapes().captures().clone();
    (session.stores.load(Ordering::Acquire), captures)
}

/// Finds the bursts of `input` with `settings` as a job, in place of a result found before.
pub(crate) fn start(session: &Arc<Session>, cx: &CallContext, input: TrackRef, settings: BurstsSettings) -> Reply<JobId> {
    if let Some(why) = settings.refused() {
        return Err(invalid(1, why));
    }
    let me = session.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let (store, captures) = store_now(session);
    room(&mut locked(&session.bursts), (store, &captures), input)?;
    let nonce = nonce_of(session, input)?;
    let options = sw_capture::eventfull_store::RunOptions {
        nonce,
        ..sw_capture::eventfull_store::RunOptions::deterministic()
    };
    let bursts = Bursts::begin(captures.store(), (input.tape, input.track), producer(settings), options).map_err(|e| refused(&e))?;
    let output = TrackRef { tape: bursts.run(), track: bursts.track() };
    let Ok((job, stop)) = locked(&session.jobs).start(PATH, me.id, PHASE) else {
        close(&captures, bursts, true);
        return Err(CallError::Api(SessionError::Limit {
            limit: LimitError::TooMany { max: sw_session_api::JOBS_MAX as u32 },
        }));
    };
    let entry = Entry {
        input,
        settings,
        job: Some(job),
        output,
        found: 0,
        captures: captures.clone(),
        finding: Some(stop.clone()),
    };
    let put = put(&mut locked(&session.bursts), (store, &captures), entry);
    let old = match put {
        Ok(old) => old,
        Err(full) => {
            close(&captures, bursts, true);
            locked(&session.jobs).end(job, Ended::Cancelled);
            return Err(full);
        }
    };
    if let Some(old) = old {
        retire(&old);
    }
    spawn(session, captures, bursts, (job, stop));
    Ok(job)
}

/// Refused when a new result finds the list of store `store` full.
fn room(list: &mut List, store: (u64, &Captures), input: TrackRef) -> Reply<()> {
    let entries = list.of(store);
    if !entries.iter().any(|e| e.input == input) && entries.len() >= BURSTS_MAX {
        return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max: BURSTS_MAX as u32 } }));
    }
    Ok(())
}

/// Lists `entry` in place of the result of its input: the one it replaces.
fn put(list: &mut List, store: (u64, &Captures), entry: Entry) -> Reply<Option<Entry>> {
    room(list, store, entry.input)?;
    let entries = list.of(store);
    let old = entries.iter().position(|e| e.input == entry.input).map(|at| entries.remove(at));
    entries.push(entry);
    Ok(old)
}

/// A nonce for a run of the session, refused for an input on a tape the session does not hold.
fn nonce_of(session: &Session, input: TrackRef) -> Reply<u64> {
    let mut tapes = session.tapes();
    if !tapes.list().iter().any(|tape| tape.id() == input.tape) {
        return Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownTape }));
    }
    Ok(tapes.take_nonce())
}

/// Starts the task that runs job `job`; a task that cannot start fails the job.
fn spawn(session: &Arc<Session>, captures: Captures, bursts: Bursts, (job, stop): (JobId, Stop)) {
    let task = Arc::clone(session);
    let work = Box::pin(async move { find(&task, &captures, bursts, (job, &stop)) });
    if let Err(error) = session.tasks.spawn("sw-bursts", work) {
        failed(&error);
        settle(session, job, None);
        locked(&session.jobs).end(job, Ended::Failed("no task started"));
    }
    session.note(ChangeKind::Jobs);
}

/// The session's bursts results, of its store now.
pub(crate) fn list(session: &Session) -> Vec<BurstsInfo> {
    let (store, captures) = store_now(session);
    let mut list = locked(&session.bursts);
    list.of((store, &captures)).iter().map(info).collect()
}

/// What `session.bursts` says of `entry`.
fn info(entry: &Entry) -> BurstsInfo {
    BurstsInfo {
        input: entry.input,
        settings: entry.settings,
        job: entry.job,
        found: Count::new(entry.found),
        output: entry.output,
    }
}

/// Drops the bursts of `input`: their job is cancelled and their run hidden.
pub(crate) fn drop_one(session: &Session, input: TrackRef) -> Reply<()> {
    let (store, captures) = store_now(session);
    let mut list = locked(&session.bursts);
    let entries = list.of((store, &captures));
    let at = entries.iter().position(|entry| entry.input == input);
    let old = entries.remove(at.ok_or(CallError::Api(SessionError::NotFound))?);
    drop(list);
    retire(&old);
    session.note(ChangeKind::Jobs);
    Ok(())
}

/// Drops the bursts of the series tracks of `tape`, a tape removed.
pub(crate) fn drop_of_tape(session: &Session, tape: sw_api_types::TapeId) {
    let mut list = locked(&session.bursts);
    let (gone, kept) = core::mem::take(&mut list.entries).into_iter().partition(|entry| entry.input.tape == tape);
    list.entries = kept;
    drop(list);
    for old in &gone {
        retire(old);
    }
    if !gone.is_empty() {
        session.note(ChangeKind::Jobs);
    }
}

/// Takes `old` off the timeline: a job still running is asked to stop and drops its run then ([settle]), the run of
/// one that ended is dropped now.
fn retire(old: &Entry) {
    match &old.finding {
        Some(stop) => stop.ask(),
        None => drop_run(&old.captures, old.output.tape),
    }
}

/// Runs the job: reads of the input until all it holds sealed is read or the job is asked to stop.
fn find(session: &Session, captures: &Captures, mut bursts: Bursts, (job, stop): (JobId, &Stop)) {
    let ended = loop {
        if stop.asked() {
            break Ok(false);
        }
        let read = match bursts.step() {
            Ok(read) => read,
            Err(error) => break Err(error),
        };
        set_found(session, job, bursts.found());
        locked(&session.jobs).progress(job, permille(read).unbounded(), PHASE);
        if read.is_done() {
            break Ok(true);
        }
    };
    let run = bursts.run();
    let found = close(captures, bursts, false);
    if !settle(session, job, found) {
        drop_run(captures, run);
    }
    let end = match &ended {
        Ok(true) => Ended::Done,
        Ok(false) => Ended::Cancelled,
        Err(error) => {
            failed(error);
            Ended::Failed(&error.to_string())
        }
    };
    locked(&session.jobs).end(job, end);
    session.note(ChangeKind::Jobs);
}

/// Notes that job `job` no longer runs, its run closed with `found` bursts: whether its result is still listed, its
/// run then the list's to drop; else the job drops it.
fn settle(session: &Session, job: JobId, found: Option<u64>) -> bool {
    let mut list = locked(&session.bursts);
    let entry = list.entries.iter_mut().find(|entry| entry.job == Some(job));
    entry
        .map(|entry| {
            entry.finding = None;
            entry.found = found.unwrap_or(entry.found);
        })
        .is_some()
}

/// Notes the bursts job `job` found so far.
fn set_found(session: &Session, job: JobId, found: u64) {
    let mut list = locked(&session.bursts);
    let entry = list.entries.iter_mut().find(|entry| entry.job == Some(job));
    if let Some(entry) = entry.filter(|entry| entry.found != found) {
        entry.found = found;
        drop(list);
        session.note(ChangeKind::Jobs);
    }
}

/// Closes the run of `bursts`, the bursts still open written cut, and hides it when `dropped`: how many it holds.
fn close(captures: &Captures, bursts: Bursts, dropped: bool) -> Option<u64> {
    let run = bursts.run();
    let found = bursts.found();
    let closed = bursts.finish();
    if dropped {
        drop_run(captures, run);
    }
    match closed {
        Ok(()) => Some(found),
        Err(error) => {
            failed(&error);
            None
        }
    }
}

/// Drops run `run` of `captures`, a result no longer shown.
fn drop_run(captures: &Captures, run: RunId) {
    if let Err(error) = captures.drop_run(run) {
        failed(&error);
    }
}

/// How much of the input is read, in thousandths: 0 to 1000.
fn permille(read: sw_capture::BurstsRead) -> Done {
    let Some(sealed) = core::num::NonZeroU64::new(read.sealed.get()) else {
        return Done::bounded(1000);
    };
    let done = read.read.get().min(sealed.get()).saturating_mul(1000) / sealed;
    Done::try_new(u16::try_from(done).unwrap_or(1000)).unwrap_or(Done::bounded(1000))
}

/// The detector's settings for those of the wire.
fn producer(settings: BurstsSettings) -> sw_capture::BurstsSettings {
    let hysteresis = |t: Thresholds| Hysteresis { on: t.on, off: t.off };
    sw_capture::BurstsSettings {
        channel: settings.channel,
        short: settings.short,
        long: settings.long,
        level: settings.level.map(hysteresis),
        ratio: settings.ratio.map(hysteresis),
        gap: settings.gap,
        longest: settings.longest,
        fft: settings.fft.get(),
    }
}

/// The wire's settings for those of the detector; `None` for those the wire refuses.
fn wire(settings: sw_capture::BurstsSettings) -> Option<BurstsSettings> {
    let thresholds = |h: Hysteresis| Thresholds { on: h.on, off: h.off };
    let wire = BurstsSettings {
        channel: settings.channel,
        short: settings.short,
        long: settings.long,
        level: settings.level.map(thresholds),
        ratio: settings.ratio.map(thresholds),
        gap: settings.gap,
        longest: settings.longest,
        fft: Count::new(settings.fft),
    };
    wire.refused().is_none().then_some(wire)
}

/// The answer to bursts that did not begin.
fn refused(error: &BurstsError) -> CallError<SessionError> {
    failed(error);
    match error {
        BurstsError::Input(_) => CallError::Api(SessionError::NotSeries),
        BurstsError::Settings(_) | BurstsError::Rate(_) => invalid(1, "settings out of range at the input's rate"),
        other => Error::internal(other.to_string()).into(),
    }
}

/// Bursts did not begin, run or close because of `error`.
fn failed(error: &dyn core::error::Error) {
    logweaver_marks::warn!(
        name: "bursts.failed",
        "bursts failed: {error}",
        error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
    );
}

/// A preset of the app's settings that `session.bursts_presets` leaves out, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetLeftOut {
    /// Its name.
    pub name: String,
    /// Why it is left out.
    pub why: &'static str,
}

impl core::fmt::Display for PresetLeftOut {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "the bursts preset {:?} is left out: {}", self.name, self.why)
    }
}

/// The presets of `settings` the command API lists, the first [PRESETS_MAX] it takes, and those it leaves out.
pub(crate) fn presets(settings: &sw_settings::BurstsSettings) -> (Vec<BurstsPresetOwned>, Vec<PresetLeftOut>) {
    let mut taken = Vec::new();
    let mut left_out = Vec::new();
    for preset in &settings.presets {
        let why = match preset_of(preset) {
            Ok(_) if taken.len() >= PRESETS_MAX => "past the presets the menu holds",
            Ok(wire) => {
                taken.push(wire);
                continue;
            }
            Err(why) => why,
        };
        left_out.push(PresetLeftOut { name: preset.name.clone(), why });
    }
    (taken, left_out)
}

/// The command API's preset for `preset` of the settings; why it is refused.
fn preset_of(preset: &sw_settings::BurstsPreset) -> Result<BurstsPresetOwned, &'static str> {
    let Ok(name) = MaxLen::new(preset.name.clone()) else {
        return Err("its name is over 64 bytes");
    };
    let thresholds = |t: sw_settings::Thresholds| Thresholds { on: t.on, off: t.off };
    let settings = BurstsSettings {
        channel: preset.channel,
        short: preset.short,
        long: preset.long,
        level: preset.level.map(thresholds),
        ratio: preset.ratio.map(thresholds),
        gap: preset.gap,
        longest: preset.longest,
        fft: preset.fft,
    };
    match settings.refused() {
        Some(why) => Err(why),
        None => Ok(BurstsPresetOwned { name, settings }),
    }
}
