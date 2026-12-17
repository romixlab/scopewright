//! `session.spectrogram`: the spectrogram of a sound track as a job (TL-10).
//!
//! The command checks the settings and the track and begins the result's run, then a task of its own reads the sound
//! in batches and writes the time steps; the result shows over its grid track as it grows, which the timeline draws
//! as a heat-map lane. A track keeps one spectrogram: new settings cancel and drop the one before. The job checks
//! its stop flag between batches; a job whose spectrogram was dropped or replaced drops its own run when it stops.

use crate::calls::{connection, invalid};
use crate::jobs::{Ended, Stop};
use crate::lock::locked;
use crate::marks;
use crate::spectrograms::Entry;
use crate::state::Session;
use std::num::{NonZeroU64, NonZeroUsize};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::{LimitError, LookupError, RunId, TrackId, TrackRef};
use sw_capture::Captures;
use sw_session_api::{ChangeKind, SessionError, SpectrogramInfo, SpectrogramSettings, SpectrumEngine, SpectrumWindow};
use sw_sound::{EngineKind, SoundError, Spectrogram, WindowKind};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_si::Count;
use ww_si::exact_units::{Fixed, Range, prefix::Milli, units::Ratio};
use ww_si::units::Sample;

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Samples of the sound a job reads between two looks at its stop flag: about a second at 192 kHz.
const BATCH: Count<Sample, u64> = Count::new(1 << 18);
/// Most threads one spectrogram computes on; it takes at most half the machine's.
const THREADS_MAX: usize = 8;
/// The phase a spectrogram's job is in while it runs.
const PHASE: &str = "computing";
/// The command a spectrogram's job names.
const PATH: &str = "session.spectrogram";
/// What the log says of a spectrogram that failed.
const SPECTROGRAM_FAILED: &str = "a spectrogram failed";

/// How much of a job is done, in thousandths: 0 to 1000.
type Done = Fixed<Ratio, Milli, u16, Range<0, 1000>>;

/// Computes the spectrogram of `input` with `settings` as a job, in place of one computed before.
pub(crate) fn start(
    session: &Arc<Session>,
    cx: &CallContext,
    input: TrackRef,
    settings: SpectrogramSettings,
) -> Reply<sw_session_api::JobId> {
    if let Some(why) = settings.refused() {
        return Err(invalid(1, why));
    }
    let me = session.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let store = session.stores.load(Ordering::Acquire);
    locked(&session.spectrograms).room(store, input)?;
    let (captures, nonce) = tape_of(session, input)?;
    let options = sw_capture::eventfull_store::RunOptions {
        nonce,
        ..sw_capture::eventfull_store::RunOptions::deterministic()
    };
    let begun = Spectrogram::begin(Arc::clone(captures.store()), (input.run, input.track), producer(settings), options, threads());
    let spectrogram = begun.map_err(|error| refused(&error))?;
    let run = spectrogram.run();
    let started = locked(&session.jobs).start(PATH, me.id, PHASE);
    let Ok((job, stop)) = started else {
        close(&captures, spectrogram, true);
        return Err(CallError::Api(SessionError::Limit {
            limit: LimitError::TooMany { max: sw_session_api::JOBS_MAX as u32 },
        }));
    };
    let entry = Entry {
        input,
        settings,
        job,
        run,
        output: None,
        captures: captures.clone(),
        store,
        computing: Some(stop.clone()),
    };
    let put = locked(&session.spectrograms).put(entry);
    let old = match put {
        Ok(old) => old,
        Err(full) => {
            close(&captures, spectrogram, true);
            locked(&session.jobs).end(job, Ended::Cancelled);
            return Err(full);
        }
    };
    if let Some(old) = old {
        retire(&old);
    }
    spawn(session, captures, spectrogram, (job, stop));
    Ok(job)
}

/// The captures of the run of `input`, and a nonce for a run of the spectrogram.
fn tape_of(session: &Session, input: TrackRef) -> Reply<(Captures, u64)> {
    let mut tapes = session.tapes();
    if tapes.run(input.run).is_none() {
        return Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownTape }));
    }
    Ok((tapes.captures().clone(), tapes.take_nonce()))
}

/// Starts the task that computes job `job`'s spectrogram; a task that cannot start fails the job.
fn spawn(session: &Arc<Session>, captures: Captures, spectrogram: Spectrogram, (job, stop): (sw_session_api::JobId, Stop)) {
    let task = Arc::clone(session);
    let work = Box::pin(async move { compute(&task, &captures, spectrogram, (job, &stop)) });
    if let Err(error) = session.tasks.spawn("sw-spectrogram", work) {
        marks::sound_failed(SPECTROGRAM_FAILED, &error);
        settle(session, job);
        locked(&session.jobs).end(job, Ended::Failed("no task started"));
    }
    session.note(ChangeKind::Jobs);
}

/// The session's spectrograms, of its store now.
pub(crate) fn list(session: &Session) -> Vec<SpectrogramInfo> {
    let store = session.stores.load(Ordering::Acquire);
    let list = locked(&session.spectrograms);
    list.0
        .iter()
        .filter(|entry| entry.store == store)
        .map(|entry| SpectrogramInfo {
            input: entry.input,
            settings: entry.settings,
            job: entry.job,
            output: entry.output.map(|track| TrackRef { run: entry.run, track }),
        })
        .collect()
}

/// Drops the spectrogram of `input`: its job is cancelled and its run hidden.
pub(crate) fn drop_one(session: &Session, input: TrackRef) -> Reply<()> {
    let store = session.stores.load(Ordering::Acquire);
    let mut list = locked(&session.spectrograms);
    let at = list.0.iter().position(|entry| entry.input == input && entry.store == store);
    let old = list.0.remove(at.ok_or(CallError::Api(SessionError::NotFound))?);
    drop(list);
    retire(&old);
    session.note(ChangeKind::Jobs);
    Ok(())
}

/// Drops the spectrograms of the sound tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs(session: &Session, runs: &[sw_api_types::RunId]) {
    let mut list = locked(&session.spectrograms);
    let (gone, kept) = core::mem::take(&mut list.0).into_iter().partition(|entry| runs.contains(&entry.input.run));
    list.0 = kept;
    drop(list);
    for old in &gone {
        retire(old);
    }
    if !gone.is_empty() {
        session.note(ChangeKind::Jobs);
    }
}

/// Takes `old`, out of the list, off the timeline: a job still computing is asked to stop and drops its run then
/// ([settle]), the run of one that ended is dropped now.
fn retire(old: &Entry) {
    match &old.computing {
        Some(stop) => stop.ask(),
        None => drop_run(&old.captures, old.run),
    }
}

/// Runs the job: batches of the sound until it is read or the job is asked to stop.
fn compute(session: &Session, captures: &Captures, mut spectrogram: Spectrogram, (job, stop): (sw_session_api::JobId, &Stop)) {
    let mut output = None;
    let ended = loop {
        if stop.asked() {
            break Ok(false);
        }
        let read = match spectrogram.step(BATCH) {
            Ok(read) => read,
            Err(error) => break Err(error),
        };
        if output.is_none() && spectrogram.track().is_some() {
            output = spectrogram.track();
            set_output(session, job, output);
        }
        locked(&session.jobs).progress(job, permille(read).unbounded(), PHASE);
        if read.is_done() {
            break Ok(true);
        }
    };
    let run = spectrogram.run();
    close(captures, spectrogram, false);
    if !settle(session, job) {
        drop_run(captures, run);
    }
    let end = match &ended {
        Ok(true) => Ended::Done,
        Ok(false) => Ended::Cancelled,
        Err(error) => {
            marks::sound_failed(SPECTROGRAM_FAILED, error);
            Ended::Failed(&error.to_string())
        }
    };
    locked(&session.jobs).end(job, end);
    session.note(ChangeKind::Jobs);
}

/// Notes that job `job` no longer computes, its run closed: whether its spectrogram is still listed, its run then the
/// list's to drop; else the job drops it.
fn settle(session: &Session, job: sw_session_api::JobId) -> bool {
    let mut list = locked(&session.spectrograms);
    let entry = list.0.iter_mut().find(|entry| entry.job == job);
    entry.map(|entry| entry.computing = None).is_some()
}

/// Notes the grid track of job `job`'s spectrogram.
fn set_output(session: &Session, job: sw_session_api::JobId, output: Option<TrackId>) {
    if let Some(entry) = locked(&session.spectrograms).0.iter_mut().find(|entry| entry.job == job) {
        entry.output = output;
    }
    session.note(ChangeKind::Jobs);
}

/// Closes the run of `spectrogram`, and hides it when `dropped`.
fn close(captures: &Captures, spectrogram: Spectrogram, dropped: bool) {
    let run = spectrogram.run();
    if let Err(error) = spectrogram.finish() {
        marks::sound_failed(SPECTROGRAM_FAILED, &error);
    }
    if dropped {
        drop_run(captures, run);
    }
}

/// Drops run `run` of `captures`, a spectrogram's no longer shown.
fn drop_run(captures: &Captures, run: RunId) {
    if let Err(error) = captures.drop_run(run) {
        marks::sound_failed(SPECTROGRAM_FAILED, &error);
    }
}

/// How much of the sound is read, in thousandths: 0 to 1000.
fn permille(read: sw_sound::Read) -> Done {
    let Some(total) = NonZeroU64::new(read.total.get()) else {
        return Done::bounded(1000);
    };
    let done = read.read.get().min(total.get()).saturating_mul(1000) / total;
    Done::try_new(u16::try_from(done).unwrap_or(1000)).unwrap_or(Done::bounded(1000))
}

/// The producer's settings for those of the wire.
fn producer(settings: SpectrogramSettings) -> sw_sound::SpectrogramSettings {
    let window = match settings.window {
        SpectrumWindow::Rectangular => WindowKind::Rectangular,
        SpectrumWindow::BlackmanHarris => WindowKind::BlackmanHarris,
        SpectrumWindow::Hann | SpectrumWindow::Unknown(_) => WindowKind::Hann,
    };
    let engine = match settings.engine {
        SpectrumEngine::Exact => EngineKind::Exact,
        SpectrumEngine::RustFft | SpectrumEngine::Unknown(_) => EngineKind::RustFft,
    };
    sw_sound::SpectrogramSettings {
        window,
        engine,
        ..sw_sound::SpectrogramSettings::stft(settings.fft.get(), settings.overlap.get())
    }
}

/// Threads of one spectrogram: half the machine's, at least one, at most [THREADS_MAX].
fn threads() -> NonZeroUsize {
    let machine = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
    NonZeroUsize::new((machine / 2).clamp(1, THREADS_MAX)).unwrap_or(NonZeroUsize::MIN)
}

/// The answer to a spectrogram that did not begin.
fn refused(error: &SoundError) -> CallError<SessionError> {
    marks::sound_failed(SPECTROGRAM_FAILED, error);
    match error {
        SoundError::NotSound(_) | SoundError::Spectrogram(sw_sound::SpectrogramError::Input(_)) => CallError::Api(SessionError::NotSound),
        SoundError::Spectrogram(sw_sound::SpectrogramError::Settings(_)) => invalid(1, "settings the producer refuses"),
        other => Error::internal(other.to_string()).into(),
    }
}
