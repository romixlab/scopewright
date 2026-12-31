//! What an attachment that comes back with its project begins with (DEC-12): the outputs saved beside the runs they were made
//! of, and why it decodes nothing when its decoder does not run here.
//!
//! An output saved goes only once a new pass over the same run came to its end: the frames it was made of may read worse now.

use super::{Decoded, Following, SessionHost};
use crate::chain::{Inputs, Origin};
use sw_decode::{find_inputs, ports_for, recorded_as, saved_outputs};
use ww_si::Count;

impl Following {
    /// Has it stand as attached and decode nothing, as `why` says, until its script or file can be read. A script tells by
    /// itself what its text waits for.
    pub(crate) fn turn_off(&mut self, why: String) {
        if self.plan.script.is_none() {
            self.untold = Some(why.clone());
        }
        self.off = Some(why);
    }

    /// Takes back that it waits for a recording, as there is one now.
    pub(super) fn end_waiting(&mut self) {
        if core::mem::take(&mut self.is_waiting)
            && let Some(session) = self.session.upgrade()
        {
            self.forget_jobs(&*session);
        }
    }

    /// Takes every run that is there as decoded, with the output saved of it if there is one, so opening a project decodes
    /// nothing. A run that is recorded on, or a new one, is decoded.
    pub(crate) fn take_over(&mut self, session: &dyn SessionHost) {
        self.is_opening = true;
        let Inputs { captures, runs, sources, .. } = self.inputs(session);
        let saved = saved_outputs(&captures, &self.plan.recipe.name);
        for run in runs {
            let ports = ports_for(&self.plan.recipe.kind.about, sources.len());
            let Ok(Some(tracks)) = find_inputs(&captures, run, (&*ports, sources.as_slice())) else {
                continue;
            };
            let output = recorded_as(&captures, run).and_then(|of| saved.get(&of).copied());
            self.decoded.push(Decoded {
                input: run,
                tracks,
                output,
                read: Some(Count::new(0)),
                is_saved: true,
                is_whole: false,
            });
        }
        self.publish(None);
        if self.plan.origin == Origin::Recorded && self.decoded.is_empty() && self.untold.is_none() {
            let source = self
                .plan
                .sources
                .first()
                .map_or_else(String::new, |source| format!("{} {}", source.role, source.path));
            self.untold = Some(format!("its source {source} is on no tape: it waits for a recording"));
            self.is_waiting = true;
        }
    }
}
