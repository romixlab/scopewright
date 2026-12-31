//! A spill of a session's data from RAM to a project file of its own under the untitled folder (PLAT-8), on a task of
//! its own.
//!
//! The project's lock is held only to pick the file and to settle there: the store's pieces are copied with no lock of
//! the session held, so the window reads the session all along, and a recording goes on (PLAT-30). One spill runs at a
//! time; another waits for it to end. A save waits for the spill that runs, and a spill does not start while a save
//! runs. A project closed during a spill drops the file it spilled to.

use crate::project::{self, NO_FILES};
use crate::state::Session;
use core::future::poll_fn;
use core::task::{Poll, Waker};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use sw_api_types::LimitError;
use sw_capture::Captures;
use sw_session_api::{ChangeKind, JOBS_MAX, SessionError, SpillNote, SpillWhy};
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};
use ww_si::Count;

/// The task a spill copies the store on.
pub const TASK: &str = "sw-spill";

/// What a spill answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Whether a move of a session's store runs, a spill or a save, and the calls that wait for it to end.
#[derive(Default)]
pub(crate) struct Moving {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    runs: bool,
    /// The calls that wait for it to end. For a spill: a save, the reads that spill first, the keeper,
    /// `session.project.spill`, a quit. For a save: a quit.
    waiters: Vec<Waker>,
}

/// Most calls that wait for a spill at once: each job of the session, a save or a read, and as many calls of the
/// keeper and of `session.project.spill`.
const WAITERS_MAX: usize = 2 * JOBS_MAX;

impl Moving {
    /// Claims the move; false while another one runs.
    fn claim(&self) -> bool {
        !core::mem::replace(&mut locked(&self.state).runs, true)
    }

    /// Ends the move claimed, and wakes the calls that wait for it.
    fn release(&self) {
        let waiters = {
            let mut state = locked(&self.state);
            state.runs = false;
            core::mem::take(&mut state.waiters)
        };
        waiters.into_iter().for_each(Waker::wake);
    }

    /// Ready once none runs.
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

/// The moves of a session's store.
#[derive(Default)]
pub(crate) struct Moves {
    /// A spill to disk.
    pub(crate) spill: Moving,
    /// A save of its project.
    pub(crate) save: Moving,
}

/// A move of a session's store claimed, released when dropped.
pub(crate) struct Claim {
    session: Arc<Session>,
    of: fn(&Session) -> &Moving,
}

impl Claim {
    /// The move `of` `session` claimed; `None` while one runs.
    pub(crate) fn new(session: &Arc<Session>, of: fn(&Session) -> &Moving) -> Option<Self> {
        of(session).claim().then(|| Self { session: Arc::clone(session), of })
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        (self.of)(&self.session).release();
    }
}

/// What a spill moves: the store, which of the session's stores it is by their count, the file it goes to, and
/// when and why.
struct Move {
    captures: Captures,
    stores: u64,
    file: PathBuf,
    note: SpillNote,
}

/// Moves `session`'s data from RAM to a new project file under the untitled folder, because of `why`, while its runs go
/// on: see the module. Answers once it ended, with whether it moved; a session on disk already stays where it is, and
/// one that spills already waits for that spill to end.
///
/// # Errors
///
/// Unavailable without a disk; [SessionError::Io](sw_session_api::SessionError::Io) when the file cannot be made
/// or written, the data left in RAM.
pub(crate) async fn spill(session: &Arc<Session>, why: SpillWhy) -> Reply<bool> {
    let Some(claim) = Claim::new(session, |session| &session.moves.spill) else {
        session.moves.spill.ended().await?;
        return Ok(false);
    };
    let Some(to) = begun(session, why)? else { return Ok(false) };
    let (answer, answered) = futures_channel::oneshot::channel();
    let work = Box::pin(async move {
        let spilled = copied(&claim.session, to);
        drop(claim);
        // A caller gone meanwhile finds the spill in the session's storage.
        answer.send(spilled).ok();
    });
    session.tasks.spawn(TASK, work).map_err(|e| project::io("spilled", &e))?;
    answered.await.map_err(|gone| Error::internal(gone.to_string()))?
}

/// Where `session`'s store spills because of `why`, picked under the project's lock; `None` when it does not.
///
/// The store is read before the project's lock is taken: the tapes move to another store only under that lock, so
/// an unchanged count of stores under it means the store read is still the session's.
fn begun(session: &Session, why: SpillWhy) -> Reply<Option<Move>> {
    let stores = session.stores.load(Ordering::Acquire);
    let captures = session.tapes().captures().clone();
    // A store of a file stays one.
    let Some(held) = captures.held() else { return Ok(None) };
    // A store whose memory cannot be counted still spills; its note says it held nothing.
    let in_memory = held.map_or(0, |held| held.bytes.get());
    let note = SpillNote { why, at: session.clock.now(), in_memory: Count::new(in_memory) };
    let mut project = locked(&session.project);
    let project = project.as_mut().ok_or_else(|| Error::unavailable(NO_FILES))?;
    let moved = session.stores.load(Ordering::Acquire) != stores;
    // A save moves the store itself, and nudges the keeper once it ends.
    if moved || captures.spilled_to().is_some() || crate::saving::runs(session) {
        return Ok(None);
    }
    let file = project.spill_file().map_err(|e| project::io("made", &e))?;
    Ok(Some(Move { captures, stores, file, note }))
}

/// Copies the store of `to` into its file with no lock held, then settles the project there; whether it did.
fn copied(session: &Session, to: Move) -> Reply<bool> {
    let Move { captures, stores, file, note } = to;
    let spilled = captures.spill(&file);
    let here = {
        let mut project = locked(&session.project);
        let same = session.stores.load(Ordering::Acquire) == stores;
        match project.as_mut() {
            Some(project) if same && !project.ended() => {
                if spilled.is_ok() {
                    project.spilled(file.clone(), Some(note));
                }
                true
            }
            _ => false,
        }
    };
    if !here {
        // The project closed during the spill, and its store with it: what spilled was dropped with it.
        project::discard(&file);
        return Ok(false);
    }
    spilled.map_err(|e| project::io("spilled", &e))?;
    crate::marks::spilled(&note);
    session.note(ChangeKind::Storage);
    Ok(true)
}
