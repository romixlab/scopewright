//! The close of a session's project (PLAT-8): what refuses it, what of the tapes goes with it, and what takes its place.

use crate::limits;
use crate::project::After;
use crate::project::Project;
use crate::project::after_close;
use crate::project::io;
use crate::project::tape_error;
use crate::state::Session;
use crate::state::moved;
use std::sync::atomic::Ordering;
use sw_capture::Captures;
use sw_session::Tapes;
use sw_session_api::SessionError;
use sw_session_clock::SessionClock;
use sw_session_host::calls::wrong_state;
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};

/// What a project command answers.
pub(crate) type Reply<T> = Result<T, CallError<SessionError>>;

/// Closes the project; refused while the session has unsaved changes, unless `discard`. Discarded, a recording stops
/// and the tapes not saved are dropped: those of an untitled project with its folder. A saved project has its
/// comments and markers as they come, so those not saved are taken back in its file.
pub(crate) fn close(session: &Session, discard: bool, after: After) -> Reply<()> {
    let mut project = locked(&session.project);
    closable(session, project.as_ref(), discard)?;
    let captures = match after {
        After::Untitled => Some(fresh(session)?),
        After::Ended => None,
    };
    close_tapes(session, project.as_ref(), discard, captures)?;
    #[cfg(not(target_arch = "wasm32"))]
    session.outside.clear();
    if let Some(project) = project.as_mut() {
        after_close(project, after);
    }
    if after == After::Untitled {
        session.forget_name();
    }
    moved(session);
    Ok(())
}

/// Refuses a close of the project of `session` as [close] does.
pub(crate) fn may_close(session: &Session, discard: bool) -> Reply<()> {
    closable(session, locked(&session.project).as_ref(), discard)
}

/// Refuses a close of `project` while a save of it runs, to its file or to a page's, or while it has unsaved changes,
/// unless `discard`.
fn closable(session: &Session, project: Option<&Project>, discard: bool) -> Reply<()> {
    #[cfg(not(target_arch = "wasm32"))]
    if crate::store_jobs::runs(session) {
        return Err(crate::store_jobs::busy());
    }
    if session.page_saving.load(Ordering::Acquire) {
        return Err(crate::page_files::busy());
    }
    if discard {
        Ok(())
    } else {
        unsaved_refused(session, project, &session.tapes())
    }
}

/// Stops the recording of `session` and closes its tapes' runs. A saved `project` takes back what it did not save, its
/// runs too; `captures`, when given, replace the tapes. The store they lay in closes, once the disk has all of its runs.
/// Without `discard` a change made since [closable] looked refuses it, and the tapes stay as they are.
fn close_tapes(session: &Session, project: Option<&Project>, discard: bool, captures: Option<Captures>) -> Reply<()> {
    // the sound cards' takes place their runs before the runs close, through the tapes (DEV-19)
    #[cfg(not(target_arch = "wasm32"))]
    sw_recording::sound_take::stop(session);
    let mut tapes = session.tapes();
    if !discard {
        // the tapes stay held from here to their end, so nothing slips in any more
        unsaved_refused(session, project, &tapes)?;
    }
    let now = session.clock.now();
    tapes.stop_recording(now);
    session.settled(&tapes);
    tapes.close_runs(now).map_err(tape_error)?;
    // [crate::finishing::settle] wrote it already; what came since may still be refused, and the session keeps its store then
    let ended = tapes.captures().finish();
    ended.map_err(|error| crate::finishing::refused(session, tapes.captures(), &error))?;
    if project.is_some_and(|project| !project.untitled_now() && !project.read_only()) {
        tapes.take_back().map_err(|e| io("taken back", &e))?;
        tapes.drop_unsaved_runs().map_err(tape_error)?;
    }
    let left = tapes.captures().clone();
    if let Some(captures) = captures {
        *tapes = Tapes::new(captures, session.record);
    }
    session.swapped(&tapes);
    let sounds = tapes.sounds_chosen();
    drop(tapes);
    session.view().set_sounds(sounds);
    session.leave(&left);
    Ok(())
}

/// The store in RAM of a new untitled project of `session`, on a clock of its own, never the one the project it
/// held before leaves behind: the two could not be compared else (PLAT-35).
pub(crate) fn fresh(session: &Session) -> Reply<Captures> {
    let limits = *locked(&session.limits);
    let wall_zero = session.clock.wall_zero();
    let generation = session.stores.load(Ordering::Acquire);
    let clock = SessionClock::new(fresh_record(session.record, generation), wall_zero);
    limits::store(&limits, session.record, clock).map_err(|e| Error::internal(e.to_string()).into())
}

/// `record` with a salt of `generation` mixed into its last 4 bytes, so each project the session goes on untitled
/// with gets a clock the one before it did not have.
fn fresh_record(record: [u8; 16], generation: u64) -> [u8; 16] {
    let salt = u32::try_from(generation).unwrap_or(u32::MAX).wrapping_add(1);
    let last = u32::from_le_bytes(record[12..].try_into().expect("4 bytes"));
    let mut own = record;
    own[12..].copy_from_slice(&(last ^ salt).to_le_bytes());
    own
}

/// Refuses while `session`, whose `tapes` are held, has changes not saved.
fn unsaved_refused(session: &Session, project: Option<&Project>, tapes: &Tapes) -> Reply<()> {
    let changed = project.map_or_else(|| tapes.unstored(), |project| project.unsaved(tapes));
    if changed || session.has_typed() { Err(unsaved()) } else { Ok(()) }
}

/// The refusal of a session with changes not saved.
fn unsaved() -> CallError<SessionError> {
    wrong_state("the session has unsaved changes: save or discard them first")
}

#[cfg(test)]
mod tests {
    use super::close;
    use crate::commands::Commands;
    use crate::project::After;
    use std::sync::{Arc, Mutex};
    use sw_actors::{Actors, Settings, actor_id};
    use sw_api_types::{ActorKind, SessionTime};
    use sw_capture::Tick;
    use sw_session::{Doer, Editor};
    use sw_session_host::lock::locked;
    use sw_session_host::{Clock, Threads};
    use wire_weaver::call::BoxFuture;
    use ww_si::Nanos;

    /// What another thread does meanwhile.
    type Meddling = Box<dyn FnOnce() + Send>;

    /// A clock that stands still, and at whose next read of the wall time something else happens: a close reads it
    /// between its look at what is unsaved and its hold of the tapes.
    #[derive(Default)]
    struct MeddledClock(Mutex<Option<Meddling>>);

    impl Clock for MeddledClock {
        fn now(&self) -> SessionTime {
            SessionTime::new(Nanos::new(0))
        }

        fn wall_zero(&self) -> Tick {
            let due = locked(&self.0).take();
            if let Some(meddling) = due {
                meddling();
            }
            Tick(0)
        }

        fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
            Box::pin(core::future::ready(()))
        }
    }

    #[test]
    fn a_comment_put_while_the_project_closes_refuses_the_close_and_stays() {
        let clock = Arc::new(MeddledClock::default());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock.clone(), Arc::new(Threads), [7; 16]);
        let session = commands.process.focused();
        let other = session.clone();
        *locked(&clock.0) = Some(Box::new(move || {
            let by = Editor {
                actor: actor_id("roman"),
                doer: Doer { name: "roman", kind: ActorKind::Person },
                now: SessionTime::new(Nanos::new(0)),
            };
            other.change_tapes(|tapes| tapes.comment(by, &[], "just in time", Vec::new())).expect("put");
        }));

        let refused = close(&session, false, After::Untitled);
        assert!(locked(&clock.0).is_none(), "the comment came while it closed");
        assert!(refused.is_err(), "the comment is not saved");
        assert_eq!(session.tapes().user_items(None, 50).items.len(), 1, "the comment is still there");
        close(&session, true, After::Untitled).expect("discarded");
        assert!(session.tapes().user_items(None, 50).items.is_empty(), "the new project has none");
    }
}
