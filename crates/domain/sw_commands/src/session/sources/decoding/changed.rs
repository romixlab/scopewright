//! What an attachment does when the text of its script changed: it compiles the new one, and lets the items of the old
//! one go run by run.

use super::added::drop_output;
use super::{COMMAND, Decoded, Following, TASK, Turn};
use crate::decoders::Unready;
use crate::host::blocking;
use crate::lock::locked;
use crate::marks;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::RunId;
use sw_capture::Captures;
use sw_decode::{Port, Why};
use sw_jobs::{Busy, Ended};
use sw_session_api::ChangeKind;

/// What failed when the items of an older text do not go.
const REPLACED: &str = "cleared of what an older text decoded";

/// What an attachment does after its script's text changed.
pub(super) enum Next {
    /// It decodes every run again.
    Decodes,
    /// It decodes nothing until the text changes again.
    Rests,
    /// The script is gone: it is detached.
    Ends,
}

impl Following {
    /// Drops what the text before made of the runs that `is_done` names.
    pub(super) fn drop_stale(&mut self, (session, captures): (&Session, &Captures), is_done: impl Fn(&Decoded) -> bool) {
        for old in self.stale.extract_if(.., |old| is_done(old)) {
            // in another store the run may never have come along
            if let Err(error) = drop_output(session, captures, &old) {
                marks::project_failed(REPLACED, &error);
            }
        }
    }

    /// Drops what the text before made, once every run is decoded with the new one; of a run the new decoder did not
    /// begin on, it stays.
    pub(super) fn drop_replaced(&mut self, session: &Session) {
        let captures = session.tapes().captures().clone();
        let kept: Vec<RunId> = self.decoded.iter().filter(|new| new.output.is_none()).map(|new| new.input).collect();
        self.drop_stale((session, &captures), |old| !kept.contains(&old.input));
    }

    /// Takes the script's text as it is now.
    pub(super) fn take_text(&mut self) -> Next {
        let Some(script) = &self.plan.script else { return Next::Decodes };
        // left from the decoding that was ended for it
        self.plan.shared.halt.take(Why::Stopped);
        let kind = match script.load(&self.plan.shared.halt) {
            Ok(kind) => Arc::new(kind),
            Err(Unready::Gone) => return Next::Ends,
            Err(why) => {
                self.untold = Some(format!("{why}; what is shown is of the text before"));
                return Next::Rests;
            }
        };
        let is_same = |(new, old): (&Port, &Port)| new.item == old.item;
        if !kind.about.inputs.iter().zip(self.plan.recipe.kind.about.inputs.iter()).all(is_same) {
            self.untold = Some("the script reads other items now: detach it, and attach it to a source of them".to_owned());
            return Next::Rests;
        }
        *locked(&self.plan.shared.kind) = Arc::clone(&kind);
        self.plan.recipe.kind = kind;
        self.stale.append(&mut self.decoded);
        self.untold = None;
        Next::Decodes
    }

    /// Takes the attachment out of those listed: its script is gone.
    pub(super) fn forgotten(&self) {
        if let Some(process) = self.plan.script.as_ref().and_then(|script| script.process()) {
            process.decoders.forget(self.plan.id);
        }
    }

    /// Takes the jobs that failed or were ended with the text before off the session's list: the new text starts clean.
    pub(super) fn forget_jobs(&mut self, session: &Session) {
        for job in self.unsettled.drain(..) {
            session.work.jobs().forget(job);
        }
        session.note(ChangeKind::Jobs);
    }

    /// Tells why the text decodes nothing, as a job that failed; with every job of the session running, the next look
    /// tries again.
    pub(super) fn tell(&mut self, session: &Session) {
        let Some(why) = self.untold.take() else { return };
        // the lock of the jobs goes before the job ends
        let started = session.work.jobs().start(COMMAND, self.plan.actor, &self.phase("not decoding"));
        match started {
            Ok((job, _)) => {
                session.work.jobs().end(job, Ended::Failed(&why));
                self.unsettled.push(job);
                session.note(ChangeKind::Jobs);
            }
            Err(Busy) => self.untold = Some(why),
        }
    }

    /// Drops what the text before made of the run of `turn`, which the new one began on.
    pub(super) async fn replace(&mut self, turn: &Turn) {
        let Some(session) = self.session.upgrade() else { return };
        let old: Vec<_> = self.stale.extract_if(.., |old| old.input == turn.run).collect();
        if old.is_empty() {
            return;
        }
        let (held, captures) = (Arc::clone(&session), turn.captures.clone());
        let dropped = blocking(&*session.tasks, TASK, move || {
            for old in &old {
                if let Err(error) = drop_output(&held, &captures, old) {
                    marks::project_failed(REPLACED, &error);
                }
            }
        });
        // without a thread for it the tracks stay until the session's store goes
        dropped.await.ok();
        session.note(ChangeKind::Sources);
    }
}

/// Takes the text of the script `following` runs as it is now, compiled off the threads that serve calls.
pub(super) async fn take_text(mut following: Following, session: &Session) -> Result<(Following, Next), String> {
    let taken = blocking(&*session.tasks, TASK, move || {
        let next = following.take_text();
        (following, next)
    });
    taken.await.map_err(|error| error.to_string())
}
