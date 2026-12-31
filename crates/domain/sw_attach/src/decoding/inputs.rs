//! The runs an attachment decodes: those it finds its inputs on, and which of them changed or went since.

use super::{COMMAND, Decoded, Following, SessionHost, Turn, drop_output};
use crate::chain::{self, Inputs, Origin};
use crate::logged;
use sw_api_types::RunId;
use sw_capture::Captures;
use sw_decode::{find_inputs, items_held, ports_for};
use sw_jobs::Busy;

impl Following {
    /// The inputs as they are now in `session`.
    pub(super) fn inputs(&self, session: &dyn SessionHost) -> Inputs {
        let links = match self.plan.origin {
            Origin::Attached => self.plan.listed.upgrade().map(|listed| listed.links(session)),
            Origin::Recorded | Origin::Saved => None,
        };
        chain::inputs(&links.unwrap_or_default(), session, (self.plan.origin, &self.plan.sources))
    }

    /// The first run not decoded yet, its job started; `None` when there is none.
    ///
    /// # Errors
    ///
    /// [Busy] when every job of the session runs.
    pub(crate) fn next_turn(&self, session: &dyn SessionHost) -> Result<Option<Turn>, Busy> {
        if self.off.is_some() {
            return Ok(None);
        }
        let Inputs { captures, runs, sources, .. } = self.inputs(session);
        let known = |run: &RunId| self.decoded.iter().any(|decoded| decoded.input == *run);
        for run in runs.into_iter().filter(|run| !known(run)) {
            let ports = ports_for(&self.plan.recipe.kind.about, sources.len());
            // a run that does not read, or holds other items under that name, is not one to decode
            let Ok(Some(tracks)) = find_inputs(&captures, run, (&*ports, sources.as_slice())) else {
                continue;
            };
            let (job, stop) = session.work().jobs().start(COMMAND, self.plan.actor, &self.phase("reading"))?;
            return Ok(Some(Turn { captures, run, tracks, job, stop }));
        }
        Ok(None)
    }

    /// Forgets the runs decoded that got more since, or are not among its inputs any more, and drops what was made of them.
    pub(super) fn forget_changed(&mut self, session: &dyn SessionHost) {
        let Inputs { captures, runs, gone, .. } = self.inputs(session);
        let stores = session.store();
        let moved = core::mem::replace(&mut self.stores, stores) != stores;
        let is_off = self.off.is_some();
        let is_old = |old: &mut Decoded| is_old((&captures, old), runs.contains(&old.input), (is_off, moved));
        let old: Vec<Decoded> = self.decoded.extract_if(.., is_old).collect();
        if !old.is_empty() {
            // a decoder that reads them stops first
            self.publish(None);
        }
        for old in old {
            // in another store the run may never have come along
            if let Err(error) = drop_output(&captures, &old)
                && !moved
            {
                logged::project_failed("cleared of a decoded track", &error);
            }
        }
        if moved || gone.is_some() {
            self.drop_stale(&captures, |_| true);
        }
    }

    /// Notes to tell once that the decoder it reads from is gone, and takes that back when it is there again.
    pub(super) fn note_source(&mut self, session: &dyn SessionHost) {
        match (self.inputs(session).gone, self.is_orphan) {
            (Some(why), false) => {
                self.is_orphan = true;
                self.untold = Some(why);
            }
            (None, true) => {
                self.is_orphan = false;
                self.untold.clone_from(&self.off);
                self.forget_jobs(session);
            }
            (Some(_), true) | (None, false) => {}
        }
    }

    /// Tells the decoders that read its outputs which runs hold them: those decoded, and the one it `writes`.
    pub(super) fn publish(&self, writes: Option<RunId>) {
        let decoded = self.decoded.iter().filter_map(|decoded| decoded.output);
        self.plan.shared.set_outputs(decoded.chain(writes).collect());
    }

    /// Whether more may come on the run of `turn`.
    pub(super) fn grows(&self, session: &dyn SessionHost, turn: &Turn) -> bool {
        let is_written = turn.captures.store().is_written(turn.run);
        // what a decoder writes ends with its pass, whatever the tapes do
        is_written && (self.plan.origin != Origin::Recorded || session.tapes().grows(turn.run))
    }

    /// Whether the decoder that wrote `run` took it back.
    pub(super) fn is_withdrawn(&self, session: &dyn SessionHost, run: RunId) -> bool {
        if self.plan.origin != Origin::Attached {
            return false;
        }
        let role = self.plan.sources.first().map_or("", |source| source.role.as_str());
        !self.plan.listed.upgrade().is_some_and(|listed| listed.offers(session, role, run))
    }

    /// Whether the decoder that wrote what it read took any of it back: what was made of that is not current any more.
    pub(super) fn is_outdated(&self, session: &dyn SessionHost) -> bool {
        self.decoded.iter().any(|decoded| self.is_withdrawn(session, decoded.input))
    }
}

/// Whether what was made of `old` goes, whose run `is_there` or not: it is decoded again where the run got more or the store
/// `moved`. Of a decoder that `is_off` nothing makes that again, so it goes with its run alone.
fn is_old((captures, old): (&Captures, &Decoded), is_there: bool, (is_off, moved): (bool, bool)) -> bool {
    if is_off {
        !is_there && !moved
    } else {
        !is_there || moved || has_more(captures, old)
    }
}

/// Whether the run of `old`, still written, holds more than was read of it.
fn has_more(captures: &Captures, old: &Decoded) -> bool {
    let held = items_held(captures, old.input, &old.tracks);
    old.read.is_some_and(|read| matches!(held, Ok(Some(held)) if held > read))
}
