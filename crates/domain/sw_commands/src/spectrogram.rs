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
use crate::shared::Shared;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::{LimitError, LookupError, RunId, TrackId, TrackRef};
use sw_capture::Captures;
use sw_session_api::{ChangeKind, SPECTROGRAMS_MAX, SessionError, SpectrogramInfo, SpectrogramSettings, SpectrumEngine, SpectrumWindow};
use sw_sound::{EngineKind, SoundError, Spectrogram, WindowKind};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_si::units::Sample;
use ww_si::{Count, Permille};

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

/// A spectrogram of the session.
pub(crate) struct Entry {
    input: TrackRef,
    settings: SpectrogramSettings,
    job: sw_session_api::JobId,
    /// The result's run.
    run: RunId,
    /// The result's grid track, once written.
    output: Option<TrackId>,
    /// The store it is in, and which of the session's stores that is ([Shared::stores]).
    captures: Captures,
    store: u64,
}

/// The session's spectrograms, at most [SPECTROGRAMS_MAX], one per input track.
#[derive(Default)]
pub(crate) struct Spectrograms(Vec<Entry>);

/// Computes the spectrogram of `input` with `settings` as a job, in place of one computed before.
pub(crate) fn start(
    shared: &Arc<Shared>,
    cx: &CallContext,
    input: TrackRef,
    settings: SpectrogramSettings,
) -> Reply<sw_session_api::JobId> {
    if let Some(why) = settings.refused() {
        return Err(invalid(1, why));
    }
    let me = shared.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let store = shared.stores.load(Ordering::Acquire);
    let mut list = locked(&shared.spectrograms);
    list.0.retain(|entry| entry.store == store);
    let before = list.0.iter().position(|entry| entry.input == input);
    if before.is_none() && list.0.len() >= SPECTROGRAMS_MAX {
        return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max: SPECTROGRAMS_MAX as u32 } }));
    }
    let (captures, nonce) = {
        let mut tapes = shared.tapes();
        if !tapes.list().iter().any(|tape| tape.id() == input.tape) {
            return Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownTape }));
        }
        (tapes.captures().clone(), tapes.take_nonce())
    };
    let options = sw_capture::eventfull_store::RunOptions {
        nonce,
        ..sw_capture::eventfull_store::RunOptions::deterministic()
    };
    let begun = Spectrogram::begin(Arc::clone(captures.store()), (input.tape, input.track), producer(settings), options, threads());
    let spectrogram = begun.map_err(|error| refused(&error))?;
    let run = spectrogram.run();
    let Ok((job, stop)) = locked(&shared.jobs).start(PATH, me.id, PHASE) else {
        close(&captures, spectrogram, true);
        return Err(CallError::Api(SessionError::Limit {
            limit: LimitError::TooMany { max: sw_session_api::JOBS_MAX as u32 },
        }));
    };
    if let Some(at) = before {
        let old = list.0.remove(at);
        retire(shared, &old);
    }
    list.0.push(Entry {
        input,
        settings,
        job,
        run,
        output: None,
        captures: captures.clone(),
        store,
    });
    drop(list);
    let task = Arc::clone(shared);
    let work = Box::pin(async move { compute(&task, &captures, spectrogram, (job, &stop)) });
    if let Err(error) = shared.tasks.spawn("sw-spectrogram", work) {
        marks::spectrogram_failed(&error);
        locked(&shared.jobs).end(job, Ended::Failed("no task started"));
    }
    shared.note(ChangeKind::Jobs);
    Ok(job)
}

/// The session's spectrograms, of its store now.
pub(crate) fn list(shared: &Shared) -> Vec<SpectrogramInfo> {
    let store = shared.stores.load(Ordering::Acquire);
    let list = locked(&shared.spectrograms);
    list.0
        .iter()
        .filter(|entry| entry.store == store)
        .map(|entry| SpectrogramInfo {
            input: entry.input,
            settings: entry.settings,
            job: entry.job,
            output: entry.output.map(|track| TrackRef { tape: entry.run, track }),
        })
        .collect()
}

/// Drops the spectrogram of `input`: its job is cancelled and its run hidden.
pub(crate) fn drop_one(shared: &Shared, input: TrackRef) -> Reply<()> {
    let store = shared.stores.load(Ordering::Acquire);
    let mut list = locked(&shared.spectrograms);
    let at = list.0.iter().position(|entry| entry.input == input && entry.store == store);
    let old = list.0.remove(at.ok_or(CallError::Api(SessionError::NotFound))?);
    retire(shared, &old);
    drop(list);
    shared.note(ChangeKind::Jobs);
    Ok(())
}

/// Drops the spectrograms of the sound tracks of `tape`, a tape removed.
pub(crate) fn drop_of_tape(shared: &Shared, tape: sw_api_types::TapeId) {
    let mut list = locked(&shared.spectrograms);
    let (gone, kept) = core::mem::take(&mut list.0).into_iter().partition(|entry| entry.input.tape == tape);
    list.0 = kept;
    for old in &gone {
        retire(shared, old);
    }
    drop(list);
    if !gone.is_empty() {
        shared.note(ChangeKind::Jobs);
    }
}

/// Takes `old` off the timeline: a running job is asked to stop and drops its run then, an ended one's run is hidden
/// now. The caller holds the list, so a job doesn't end in between.
fn retire(shared: &Shared, old: &Entry) {
    let running = locked(&shared.jobs)
        .get(old.job)
        .is_some_and(|job| job.state == sw_session_api::JobStateOwned::Running);
    if running {
        locked(&shared.jobs).cancel(old.job);
    } else if let Err(error) = old.captures.drop_run(old.run) {
        marks::spectrogram_failed(&error);
    }
}

/// Runs the job: batches of the sound until it is read or the job is asked to stop.
fn compute(shared: &Shared, captures: &Captures, mut spectrogram: Spectrogram, (job, stop): (sw_session_api::JobId, &Stop)) {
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
            set_output(shared, job, output);
        }
        locked(&shared.jobs).progress(job, permille(read), PHASE);
        if read.is_done() {
            break Ok(true);
        }
    };
    let list = locked(&shared.spectrograms);
    let kept = list.0.iter().any(|entry| entry.job == job);
    close(captures, spectrogram, !kept);
    let mut jobs = locked(&shared.jobs);
    match &ended {
        Ok(true) => jobs.end(job, Ended::Done),
        Ok(false) => jobs.end(job, Ended::Cancelled),
        Err(error) => {
            marks::spectrogram_failed(error);
            jobs.end(job, Ended::Failed(&error.to_string()));
        }
    }
    drop((jobs, list));
    shared.note(ChangeKind::Jobs);
}

/// Notes the grid track of job `job`'s spectrogram.
fn set_output(shared: &Shared, job: sw_session_api::JobId, output: Option<TrackId>) {
    if let Some(entry) = locked(&shared.spectrograms).0.iter_mut().find(|entry| entry.job == job) {
        entry.output = output;
    }
    shared.note(ChangeKind::Jobs);
}

/// Closes the run of `spectrogram`, and hides it when `dropped`.
fn close(captures: &Captures, spectrogram: Spectrogram, dropped: bool) {
    let run = spectrogram.run();
    if let Err(error) = spectrogram.finish() {
        marks::spectrogram_failed(&error);
    }
    if dropped && let Err(error) = captures.drop_run(run) {
        marks::spectrogram_failed(&error);
    }
}

/// How much of the sound is read, in thousandths.
fn permille(read: sw_sound::Read) -> Permille<u16> {
    let total = read.total.get().max(1);
    let done = read.read.get().min(total).saturating_mul(1000) / total;
    Permille::new(u16::try_from(done).unwrap_or(1000))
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
    marks::spectrogram_failed(error);
    match error {
        SoundError::NotSound(_) | SoundError::Spectrogram(sw_sound::SpectrogramError::Input(_)) => CallError::Api(SessionError::NotSound),
        SoundError::Spectrogram(sw_sound::SpectrogramError::Settings(_)) => invalid(1, "settings the producer refuses"),
        other => Error::internal(other.to_string()).into(),
    }
}
