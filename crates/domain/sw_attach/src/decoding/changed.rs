//! What an attachment does when the text of its script changed: it compiles the new one, and lets the items of the old
//! one go run by run. One made from a file does the same once it is attached again. What it left in a saved
//! project goes run by run too, each once a new pass over the same items came to its end.

use super::{COMMAND, Decoded, Following, SessionHost, TASK, Turn, drop_output};
use crate::logged;
use crate::unready::Unready;
use std::sync::Arc;
use sw_api_types::RunId;
use sw_capture::Captures;
use sw_decode::{Port, Why};
use sw_jobs::{Busy, Ended};
use sw_session_api::ChangeKind;
use sw_session_host::host::blocking;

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
    pub(super) fn drop_stale(&mut self, captures: &Captures, is_done: impl Fn(&Decoded) -> bool) {
        for old in self.stale.extract_if(.., |old| is_done(old)) {
            // in another store the run may never have come along
            if let Err(error) = drop_output(captures, &old) {
                logged::project_failed(REPLACED, &error);
            }
        }
    }

    /// Drops what the text before made, once every run is decoded with the new one; of a run the new decoder did not
    /// begin on, it stays.
    pub(super) fn drop_replaced(&mut self, session: &dyn SessionHost) {
        let captures = session.tapes().captures().clone();
        let of =
            |is_it: fn(&Decoded) -> bool| -> Vec<RunId> { self.decoded.iter().filter(|new| is_it(new)).map(|new| new.input).collect() };
        let (kept, unfinished) = (of(|new| new.output.is_none()), of(|new| !new.is_whole));
        self.drop_stale(&captures, |old| !kept.contains(&old.input) && !(old.is_saved && unfinished.contains(&old.input)));
    }

    /// Takes the script's text as it is now.
    pub(super) fn take_text(&mut self) -> Next {
        let Some(script) = &self.plan.script else {
            return self.take_made();
        };
        let is_opening = core::mem::take(&mut self.is_opening);
        // left from the decoding that was ended for it
        self.plan.shared.halt.take(Why::Stopped);
        let kind = match script.load(&self.plan.shared.halt) {
            Ok(kind) => Arc::new(kind),
            Err(why) if self.off.is_some() => return self.stay_off(why.to_string()),
            Err(Unready::Gone) => return Next::Ends,
            Err(why) => {
                self.untold = Some(format!("{why}; what is shown is of the text before"));
                return Next::Rests;
            }
        };
        let is_same = |(new, old): (&Port, &Port)| new.item.krate == old.item.krate && new.item.path == old.item.path;
        let (new, old) = (&kind.about.inputs, &self.plan.recipe.kind.about.inputs);
        if new.len() != old.len() || !new.iter().zip(old.iter()).all(is_same) {
            let why = "the script reads other items now: detach it, and attach it to a source of them".to_owned();
            if self.off.is_some() {
                return self.stay_off(why);
            }
            self.untold = Some(why);
            return Next::Rests;
        }
        self.plan.shared.set_kind(Arc::clone(&kind));
        self.plan.recipe.kind = kind;
        self.off = None;
        if !is_opening {
            self.stale.append(&mut self.decoded);
            self.publish(None);
            self.untold = None;
        }
        Next::Decodes
    }

    /// Leaves a decoder off that did not run yet, now because of `why`.
    fn stay_off(&mut self, why: String) -> Next {
        self.untold = Some(why.clone());
        self.off = Some(why);
        Next::Rests
    }

    /// Takes the decoder made from a file as it was attached last.
    fn take_made(&mut self) -> Next {
        let kind = self.plan.shared.kind();
        if !Arc::ptr_eq(&kind, &self.plan.recipe.kind) {
            self.plan.recipe.kind = kind;
            self.off = None;
            self.stale.append(&mut self.decoded);
            self.publish(None);
        }
        Next::Decodes
    }

    /// Takes the attachment out of those listed: its script is gone.
    pub(super) fn forgotten(&self) {
        if let Some(listed) = self.plan.listed.upgrade() {
            listed.forget(&self.session, self.plan.id);
        }
    }

    /// Takes the jobs that failed or were ended with the text before off the session's list: the new text starts clean.
    pub(super) fn forget_jobs(&mut self, session: &dyn SessionHost) {
        for job in self.unsettled.drain(..) {
            session.work().jobs().forget(job);
        }
        self.plan.shared.set_settled(true);
        session.note(ChangeKind::Jobs);
    }

    /// Tells why the text decodes nothing, as a job that failed; with every job of the session running, the next look
    /// tries again.
    pub(super) fn tell(&mut self, session: &dyn SessionHost) {
        let Some(why) = self.untold.take() else { return };
        // the lock of the jobs goes before the job ends
        let started = session.work().jobs().start(COMMAND, self.plan.actor, &self.phase("not decoding"));
        match started {
            Ok((job, _)) => {
                session.work().jobs().end(job, Ended::Failed(&why));
                self.unsettled.push(job);
                session.note(ChangeKind::Jobs);
            }
            Err(Busy) => self.untold = Some(why),
        }
    }

    /// Drops what the text before made of the run of `turn`, which the new one began on; what of it came with the project
    /// (`is_saved`) goes only once the new one came to its end.
    pub(super) async fn replace(&mut self, turn: &Turn, is_saved: bool) {
        let Some(session) = self.session.upgrade() else { return };
        let old: Vec<_> = self.stale.extract_if(.., |old| old.input == turn.run && old.is_saved == is_saved).collect();
        if old.is_empty() {
            return;
        }
        let captures = turn.captures.clone();
        let dropped = blocking(&**session.tasks(), TASK, move || {
            for old in &old {
                if let Err(error) = drop_output(&captures, old) {
                    logged::project_failed(REPLACED, &error);
                }
            }
        });
        // without a thread for it the tracks stay until the session's store goes
        dropped.await.ok();
        session.note(ChangeKind::Sources);
    }

    /// Drops what the same decoder made of the run of `turn` before the project was opened, now that `new`, a pass that came to
    /// its end, holds the same again. All else it left stays: a run dropped does not come back, and its frames may be gone.
    pub(super) async fn drop_left(&mut self, turn: &Turn, new: &Decoded) {
        let Some(output) = new.output.filter(|_| self.may_have_left) else {
            return;
        };
        // in another store the runs may never have come along
        let Some(session) = self.session.upgrade().filter(|session| session.store() == self.stores) else {
            return;
        };
        let own: Vec<RunId> = self.decoded.iter().chain(&self.stale).filter_map(|decoded| decoded.output).collect();
        let (captures, recipe) = (turn.captures.clone(), self.plan.recipe.clone());
        let dropped = blocking(&**session.tasks(), TASK, move || {
            let left = match sw_decode::left_of(&captures, &recipe, (output, &own)) {
                Ok(left) => left,
                Err(error) => {
                    logged::project_failed("read for what a decoder left", &error);
                    return true;
                }
            };
            for run in left.replaced {
                if let Err(error) = captures.drop_run(run) {
                    logged::project_failed("cleared of what a decoder left", &error);
                }
            }
            !left.others.is_empty()
        });
        // without a thread for it the tracks stay, and the next pass looks again
        self.may_have_left = dropped.await.unwrap_or(true);
        session.note(ChangeKind::Sources);
    }
}

/// Takes the text of the script `following` runs as it is now, compiled off the threads that serve calls.
pub(super) async fn take_text(mut following: Following, session: &dyn SessionHost) -> Result<(Following, Next), String> {
    let taken = blocking(&**session.tasks(), TASK, move || {
        let next = following.take_text();
        (following, next)
    });
    taken.await.map_err(|error| error.to_string())
}
