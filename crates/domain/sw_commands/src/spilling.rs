//! A spill of a session's data from RAM to a folder of its own under the untitled folder (PLAT-8), on a task of its
//! own.
//!
//! The project's lock is held only to pick the folder and to settle there: the store's pieces are copied with no lock
//! of the session held, so the window reads the session all along, and a recording goes on (PLAT-30). One spill runs
//! at a time; another waits for it to end. A save waits for the spill that runs, and a spill does not start while a
//! save runs. A project closed during a spill drops the folder it spilled to.

use crate::lock::locked;
use crate::project::{self, NO_FILES};
use crate::state::Session;
use core::future::poll_fn;
use core::task::{Poll, Waker};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use sw_api_types::LimitError;
use sw_capture::Captures;
use sw_session_api::{ChangeKind, JOBS_MAX, SessionError};
use wire_weaver::call::{CallError, Error};

/// The task a spill copies the store on.
pub const TASK: &str = "sw-spill";

/// What a spill answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Whether a spill of a session runs, and the calls that wait for it to end.
#[derive(Default)]
pub(crate) struct Spilling {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    runs: bool,
    /// The calls that wait for the spill to end: a save, the reads that spill first, the keeper, `session.spill`.
    waiters: Vec<Waker>,
}

/// Most calls that wait for a spill at once: each job of the session, a save or a read, and as many calls of the
/// keeper and of `session.spill`.
const WAITERS_MAX: usize = 2 * JOBS_MAX;

impl Spilling {
    /// Claims the spill; false while another one runs.
    fn claim(&self) -> bool {
        !core::mem::replace(&mut locked(&self.state).runs, true)
    }

    /// Ends the spill claimed, and wakes the calls that wait for it.
    fn release(&self) {
        let waiters = {
            let mut state = locked(&self.state);
            state.runs = false;
            core::mem::take(&mut state.waiters)
        };
        waiters.into_iter().for_each(Waker::wake);
    }

    /// Ready once no spill runs.
    ///
    /// # Errors
    ///
    /// [SessionError::Limit] while [WAITERS_MAX] calls wait already.
    pub(crate) async fn ended(&self) -> Reply<()> {
        poll_fn(|cx| {
            let mut state = locked(&self.state);
            if !state.runs {
                return Poll::Ready(Ok(()));
            }
            if !state.waiters.iter().any(|held| held.will_wake(cx.waker())) {
                if state.waiters.len() >= WAITERS_MAX {
                    let max = u32::try_from(WAITERS_MAX).expect("WAITERS_MAX fits a u32");
                    return Poll::Ready(Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } })));
                }
                state.waiters.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
    }
}

/// The spill of a session claimed, released when dropped.
struct Claim(Arc<Session>);

impl Claim {
    fn new(session: &Arc<Session>) -> Option<Self> {
        session.spilling.claim().then(|| Self(Arc::clone(session)))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.0.spilling.release();
    }
}

/// What a spill moves: the store, which of the session's stores it is by their count, and the folder it goes to.
struct Move {
    captures: Captures,
    stores: u64,
    folder: PathBuf,
}

/// Moves `session`'s data from RAM to a new folder under the untitled folder, while its runs go on: see the module.
/// Answers once it ended, with whether it moved; a session on disk already stays where it is, and one that spills
/// already waits for that spill to end.
///
/// # Errors
///
/// Unavailable without a disk; [SessionError::Io](sw_session_api::SessionError::Io) when the folder cannot be made
/// or written, the data left in RAM.
pub(crate) async fn spill(session: &Arc<Session>) -> Reply<bool> {
    let Some(claim) = Claim::new(session) else {
        session.spilling.ended().await?;
        return Ok(false);
    };
    let Some(to) = begun(session)? else { return Ok(false) };
    let (answer, answered) = futures_channel::oneshot::channel();
    let work = Box::pin(async move {
        let spilled = copied(&claim.0, to);
        drop(claim);
        // A caller gone meanwhile finds the spill in the session's storage.
        answer.send(spilled).ok();
    });
    session.tasks.spawn(TASK, work).map_err(|e| project::io("spilled", &e))?;
    answered.await.map_err(|gone| Error::internal(gone.to_string()))?
}

/// Where `session`'s store spills, picked under the project's lock; `None` when it does not.
///
/// The store is read before the project's lock is taken: the tapes move to another store only under that lock, so
/// an unchanged count of stores under it means the store read is still the session's.
fn begun(session: &Session) -> Reply<Option<Move>> {
    let stores = session.stores.load(Ordering::Acquire);
    let captures = session.tapes().captures().clone();
    // A store of a file stays one.
    let in_memory = captures.held().is_some();
    let mut project = locked(&session.project);
    let project = project.as_mut().ok_or_else(|| Error::unavailable(NO_FILES))?;
    let moved = session.stores.load(Ordering::Acquire) != stores;
    // A save moves the store itself, and nudges the keeper once it ends.
    if moved || !in_memory || captures.spilled_to().is_some() || crate::saving::runs(session) {
        return Ok(None);
    }
    let folder = project.spill_folder().map_err(|e| project::io("made", &e))?;
    Ok(Some(Move { captures, stores, folder }))
}

/// Copies the store of `to` into its folder with no lock held, then settles the project there; whether it did.
fn copied(session: &Session, to: Move) -> Reply<bool> {
    let Move { captures, stores, folder } = to;
    captures.spill(&folder).map_err(|e| project::io("spilled", &e))?;
    let settled = {
        let mut project = locked(&session.project);
        let same = session.stores.load(Ordering::Acquire) == stores;
        match project.as_mut() {
            Some(project) if same && !project.ended() => {
                project.spilled(folder.clone());
                true
            }
            _ => false,
        }
    };
    if !settled {
        // The project closed during the spill: what spilled was dropped with it.
        project::discard(&folder);
        return Ok(false);
    }
    session.note(ChangeKind::Storage);
    Ok(true)
}
