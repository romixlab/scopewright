//! The end of a session with its process (PLAT-8): the runs of its project end and the store closes, so its file ends
//! with its final index, as after a close of the project.
//!
//! [quit] ends each session while its work still runs; a session let go of without it ends in [dropped]. Either way a
//! session ends once. An untitled project with something in it spills to the untitled folder first, to be offered back
//! at the next start; one with nothing goes with its file. Unlike a close that discards, nothing is taken back: what a
//! person discards closes before the quit, so a recording not saved is on its tape in the file, also when nobody could
//! be asked, as after a SIGTERM.

use crate::cutting::Saw;
use crate::finishing;
use crate::process::Process;
use crate::project::Project;
use crate::project::close;
use crate::state::Session;
use crate::{marks, memory};
use std::sync::MutexGuard;
use std::sync::atomic::Ordering;
use sw_api::sw_api_types::SessionId;
use sw_capture::Captures;
use sw_session::Tapes;
use sw_session_api::SessionError;
use sw_session_host::lock::locked;
use wire_weaver::call::CallError;

/// An open session a quit asks about or waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unfinished {
    /// The session.
    pub session: SessionId,
    /// Whether a save of it or the write of its last data runs, so it may have nothing unsaved at its end.
    pub saving: bool,
}

/// The open sessions with unsaved changes, a save that runs, or data that the disk has not got yet (REC-27), oldest first.
pub(crate) fn unfinished(process: &Process) -> Vec<Unfinished> {
    let mut left = Vec::new();
    for session in process.sessions() {
        #[cfg(not(target_arch = "wasm32"))]
        let saving = crate::store_jobs::runs(&session);
        // no disk to save to
        #[cfg(target_arch = "wasm32")]
        let saving = false;
        let unwritten = session.tapes().captures().unwritten();
        let saving = saving || unwritten.is_some_and(|unwritten| unwritten.is_writing);
        if saving || unwritten.is_some() || session.info().unsaved {
            left.push(Unfinished { session: session.id, saving });
        }
    }
    left
}

/// Ends the recordings and the runs of every open session with a keep rule, and writes what they hold in RAM only, before a
/// quit: afterwards [quit] has nothing to wait for. Fails at the first session whose disk refuses it, which is named and loses
/// nothing: the person decides, or the app stays open.
pub(crate) async fn finish(process: &Process) -> Result<(), (SessionId, CallError<SessionError>)> {
    for session in process.sessions() {
        finishing::settle(&session, &Saw::ANY, false).await.map_err(|error| (session.id, error))?;
    }
    Ok(())
}

/// Ends every open session of `process`, one after the other. A spill or a save that runs goes on to its end first, as
/// it moves the store. A second quit waits for the first, so the process never ends with a file half closed.
///
/// The scripts end before all of them, on the sessions they belong to: a stop, their `on_end`, their values put back.
pub(crate) fn quit(process: &Process) {
    #[cfg(not(target_arch = "wasm32"))]
    let _closing = sw_scripts::at_quit(process);
    sw_recording::can_timers::stop_all(process);
    for session in process.sessions() {
        // forced: after a panic in the first quit the session has left, and a second one goes on to the next
        session.ended.call_once_force(|_| end_open(&session));
    }
}

/// Ends `session`, whose work may still run, unless it left.
fn end_open(session: &Session) {
    if session.left.swap(true, Ordering::AcqRel) {
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        moves_ended(session);
        // the sound cards' takes place their runs before the runs close, through the tapes (DEV-19)
        sw_recording::sound_take::stop(session);
    }
    let mut project = locked(&session.project);
    end(session, project.as_mut(), session.tapes(), |captures| session.leave(captures));
    drop(project);
    crate::demo_dongle::let_go(session);
}

/// Waits until neither a save nor a spill of `session` runs.
#[cfg(not(target_arch = "wasm32"))]
fn moves_ended(session: &Session) {
    for moves in [&session.moves.save, &session.moves.spill] {
        if let Err(error) = futures_lite::future::block_on(moves.ended()) {
            marks::project_failed("waited for", &error);
        }
    }
}

/// Ends `session` as it drops, unless [quit] did. No job of its own runs any more, as each holds it. After a panic the
/// file stays as after a crash, since what the panic left half done is not known.
pub(crate) fn dropped(session: &Session) {
    if session.left.swap(true, Ordering::AcqRel) || std::thread::panicking() {
        return;
    }
    // Nobody else holds the session, so only a lock a panic poisoned is refused.
    let (Ok(mut project), Ok(tapes)) = (session.project.try_lock(), session.tapes.try_lock()) else {
        return;
    };
    end(session, project.as_mut(), tapes, close);
}

/// Ends the recording and the runs of `tapes`, puts the tapes changed on their `project`, spills an untitled one that
/// holds something, and lets go of the store with `leave`. A project open read-only is not written to.
fn end(session: &Session, project: Option<&mut Project>, mut tapes: MutexGuard<'_, Tapes>, leave: impl FnOnce(&Captures)) {
    #[cfg(not(target_arch = "wasm32"))]
    session.outside.clear();
    let now = session.clock.now();
    tapes.stop_recording(now);
    if let Err(error) = tapes.close_runs(now) {
        marks::project_failed("ended", &error);
    }
    let empty = !tapes.holds_something();
    // a run on no tape of the file is seen by nobody, and the next start removes an untitled file that lists none
    let writable = project.as_ref().is_some_and(|project| !project.read_only());
    if writable && let Err(error) = tapes.store() {
        marks::project_failed("stored", &error);
    }
    let captures = tapes.captures().clone();
    session.swapped(&tapes);
    drop(tapes);
    last_written(&captures);
    let Some(project) = project.filter(|project| project.untitled_now()) else {
        return leave(&captures);
    };
    let dropped = empty || project.ended();
    if !dropped {
        memory::kept_at_end(project, &captures);
    }
    leave(&captures);
    if dropped {
        project.drop_scratch();
    }
}

/// Writes what the ended runs of `captures` hold in RAM only. The process ends and nobody can be asked any more, so what the
/// disk refuses ends as a hole that says so, and the log tells how much.
fn last_written(captures: &Captures) {
    let Err(error) = captures.finish() else { return };
    marks::project_failed("finished", &error);
    match captures.give_up(|_| true) {
        Ok(lost) => logweaver_marks::warn!(name: "project.data_lost", "{bytes} bytes the disk refused were lost", bytes = lost.get()),
        Err(error) => marks::project_failed("finished", &error),
    }
}

impl Drop for Session {
    /// Closes the project's file, unless the quit did: see [crate::quitting].
    fn drop(&mut self) {
        // The keeper looks again and finds the session gone.
        self.nudge.nudge();
        crate::quitting::dropped(self);
    }
}
