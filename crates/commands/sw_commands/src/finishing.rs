//! The end of runs that hold their newest data in RAM only, before a store closes or a save ends (REC-27).
//!
//! A track under a keep rule has its newest part in RAM, and the close of its run writes that part to the project. It is
//! written on a thread that may wait for the disk, with no lock of the session held, and `session.project.storage` tells how
//! far it got. A disk that refuses it loses nothing: the command fails with [SessionError::DiskFull], the session keeps its
//! project, and the same command goes on where this one stopped. Only the person gives the data up ([give_up]), or a discard
//! of the very recording.

use crate::cutting::Saw;
use crate::project::tape_error;
use crate::state::Session;
use core::future::Future;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_capture::{CaptureError, Captures, RunId};
use sw_session::Tapes;
use sw_session_api::{ChangeKind, SessionError, Unwritten};
use sw_session_host::calls::wrong_state;
use sw_session_host::host;
use sw_session_host::lock::locked;
use sw_settings::Bytes;
use wire_weaver::call::{CallError, Error};
use ww_si::Nanos;

/// What a finish answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The work that writes, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub(crate) const TASK: &str = "sw-finish";

/// How often the callers that follow the session are told how far a write got.
const TOLD_EVERY: Nanos<i64> = Nanos::new(250_000_000);

/// Which runs may lose what the disk refuses.
enum Gives {
    /// None: the project stays open.
    Nothing,
    /// These, which the person discards.
    Runs(BTreeSet<RunId>),
    /// All that ended: the whole project is discarded.
    All,
}

/// Ends the recording and the runs of `session` before its project closes, and writes what they hold in RAM only. With
/// `discard` the disk may refuse what the close drops all the same. Does nothing for a session without a keep rule on disk:
/// its close ends the runs by itself. Refused where a recording began that the call did not see.
pub(crate) async fn settle(session: &Arc<Session>, saw: &Saw, discard: bool) -> Reply<()> {
    let Some((captures, gives)) = ended(session, saw, discard)? else {
        return Ok(());
    };
    match gives {
        Gives::Nothing => finish(session, &captures).await,
        Gives::Runs(runs) => lose(session, &captures, move |run| runs.contains(&run)).await.map(drop),
        Gives::All => lose(session, &captures, |_| true).await.map(drop),
    }
}

/// Whether runs of `tapes` may hold data in RAM only: the project lies on disk and has a keep rule, or a run that ended waits.
pub(crate) fn is_needed(tapes: &Tapes) -> bool {
    let captures = tapes.captures();
    captures.held().is_none() && (!tapes.keep_rules().is_empty() || captures.unwritten().is_some())
}

/// Ends the recording and the runs of `session`, and tells the store and what of it may be lost.
fn ended(session: &Session, saw: &Saw, discard: bool) -> Reply<Option<(Captures, Gives)>> {
    let untitled = locked(&session.project).as_ref().is_none_or(crate::project::Project::untitled_now);
    {
        let tapes = session.tapes();
        if !is_needed(&tapes) {
            return Ok(None);
        }
        saw.lets(tapes.recording().map(|(at, _)| at))?;
    }
    // the sound cards' takes place their runs before the runs close, through the tapes (DEV-19)
    #[cfg(not(target_arch = "wasm32"))]
    sw_recording::sound_take::stop(session);
    let mut tapes = session.tapes();
    saw.lets(tapes.recording().map(|(at, _)| at))?;
    let now = session.clock.now();
    tapes.stop_recording(now);
    session.settled(&tapes);
    tapes.close_runs(now).map_err(tape_error)?;
    let gives = match (discard, untitled) {
        (false, _) => {
            // the ends of the runs are no change to ask about: the rest was saved before
            tapes.store().map_err(tape_error)?;
            Gives::Nothing
        }
        (true, true) => Gives::All,
        (true, false) => Gives::Runs(tapes.unsaved_runs()),
    };
    Ok(Some((tapes.captures().clone(), gives)))
}

/// Writes what the ended runs of `captures`, a store of `session`, hold in RAM only. Call it with no lock held.
///
/// # Errors
///
/// [SessionError::DiskFull] where the disk refuses it: nothing is lost, and the next call goes on.
pub(crate) async fn finish(session: &Session, captures: &Captures) -> Reply<()> {
    if captures.unwritten().is_none() {
        return Ok(());
    }
    let store = captures.clone();
    let done = told(session, host::blocking(&*session.tasks, TASK, move || store.finish())).await?;
    ended_with(session, captures, done)
}

/// Writes what the ended runs hold as [finish] does, but of those that `which` names loses what the disk refuses. Tells how
/// much that was.
async fn lose(session: &Session, captures: &Captures, which: impl Fn(RunId) -> bool + Send + 'static) -> Reply<Bytes> {
    if captures.unwritten().is_none() {
        return Ok(Bytes::new(0));
    }
    let store = captures.clone();
    let done = told(session, host::blocking(&*session.tasks, TASK, move || store.give_up(which))).await?;
    let lost = ended_with(session, captures, done)?;
    if lost.get() > 0 {
        logweaver_marks::warn!(name: "project.data_lost", "{bytes} bytes the disk refused were given up", bytes = lost.get());
    }
    Ok(lost)
}

/// Gives up what the ended runs of `session` hold in RAM only and the disk refuses, at most the `seen` that the person was
/// told of. Tells how much was lost.
pub(crate) async fn give_up(session: &Session, seen: Bytes) -> Reply<Bytes> {
    let captures = session.tapes().captures().clone();
    // the runs first: one that ends from here on is not among them
    let runs = captures.unfinished_runs();
    let Some(unwritten) = captures.unwritten() else {
        return Ok(Bytes::new(0));
    };
    if unwritten.left.get() > seen.get() {
        return Err(wrong_state("more is in RAM only than you saw: look again"));
    }
    lose(session, &captures, move |run| runs.contains(&run)).await
}

/// `done` as a command answers it, kept for [unwritten] and told to the callers that follow the session.
fn ended_with<T>(session: &Session, captures: &Captures, done: Result<T, CaptureError>) -> Reply<T> {
    let answer = done.map_err(|error| refused(session, captures, &error));
    if answer.is_ok() {
        *locked(&session.missing) = None;
    }
    session.note(ChangeKind::Storage);
    answer
}

/// The answer to a store of `session` that did not close as `error` says. It takes no lock of the project or the tapes.
pub(crate) fn refused(session: &Session, captures: &Captures, error: &CaptureError) -> CallError<SessionError> {
    crate::marks::project_failed("finished", error);
    let Some(left) = error.waits() else {
        *locked(&session.missing) = None;
        return Error::internal(error.to_string()).into();
    };
    let missing = Bytes::new(left.get().saturating_sub(free(session, captures)));
    *locked(&session.missing) = Some(missing);
    CallError::Api(SessionError::DiskFull { left, missing })
}

/// The bytes free on the disk that `captures` write to; 0 where the system does not say.
#[cfg(not(target_arch = "wasm32"))]
fn free(session: &Session, captures: &Captures) -> u64 {
    let folder = captures.store().path().and_then(std::path::Path::parent);
    folder.and_then(|folder| session.disk.space.of(folder).ok()).unwrap_or(0)
}

/// A page has no disk.
#[cfg(target_arch = "wasm32")]
fn free(_session: &Session, _captures: &Captures) -> u64 {
    0
}

/// What the ended runs of `session` hold in RAM only, for `session.project.storage`.
pub(crate) fn unwritten(session: &Session, captures: &Captures) -> Option<Unwritten> {
    let now = captures.unwritten()?;
    Some(Unwritten {
        left: now.left,
        of: now.of,
        writing: now.is_writing,
        missing: locked(&session.missing).filter(|_| !now.is_writing),
    })
}

/// `work`, with the callers that follow `session` told each [TOLD_EVERY] that what it holds changed.
async fn told<T>(session: &Session, work: impl Future<Output = T>) -> T {
    let tells = async {
        loop {
            session.note(ChangeKind::Storage);
            let next = session.clock.now().raw().saturating_add(TOLD_EVERY.get());
            session.clock.sleep_until(sw_api_types::SessionTime::new(Nanos::new(next))).await;
        }
    };
    futures_lite::future::or(work, tells).await
}
