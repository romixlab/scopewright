//! The decoder as a reader that recorded data waits for (REC-27): a keep rule lets go of a track's old data once every decoder
//! attached to it is past it.

use super::{Following, How, SessionHost};
use crate::attached::role;
use crate::chain::Origin;
use std::sync::Arc;
use sw_api_types::RunId;
use sw_capture::TrackId;
use sw_capture::keep::Reads;
use sw_decode::{Pass, Recipe, is_source};
use sw_describe::Describers;
use sw_session_api::KEEP_READER_MAX;
use sw_session_host::calls::cut;

/// What a pass tells the keep rules with.
pub(super) struct Keeps {
    role: String,
    name: String,
    recipe: Recipe,
    describers: Arc<Describers>,
}

impl Keeps {
    /// Has `pass`, over the tracks of the run `read`, tell the rules what it finds.
    pub(super) fn tell(&self, pass: &mut Pass, read: (RunId, &[TrackId])) {
        pass.keep_for((&self.role, &self.name), (&self.recipe, &self.describers), read);
    }
}

impl Following {
    /// What its next pass tells the keep rules with.
    pub(super) fn keeps(&self, session: &dyn SessionHost) -> Keeps {
        Keeps {
            role: role(self.plan.id),
            name: self.reader_name(),
            recipe: self.plan.recipe.clone(),
            describers: Arc::clone(session.describers()),
        }
    }

    /// What a person reads of it where data waits for it: `decoder-1 UART`.
    fn reader_name(&self) -> String {
        cut(&format!("{} {}", role(self.plan.id), self.plan.recipe.kind.about.name), KEEP_READER_MAX).to_owned()
    }

    /// Has what is recorded in `session` wait for it from now on, or no more once it `rests` or is off: then it reads nothing.
    pub(super) fn wait_for_it(&self, session: &dyn SessionHost, rests: bool) {
        let captures = session.tapes().captures().clone();
        let own = role(self.plan.id);
        let sources = self.plan.sources.clone();
        let reads = match (self.plan.origin, sources.first()) {
            (Origin::Recorded, _) => Some(Reads::Tracks(Arc::new(move |def| is_source(def, &sources)))),
            (Origin::Attached, Some(source)) => Some(Reads::Of(source.role.clone())),
            // what a project brought along is recorded no more
            (Origin::Saved, _) | (Origin::Attached, None) => None,
        };
        match reads.filter(|_| !rests && self.off.is_none()) {
            Some(reads) => captures.keeps().attach(&own, &self.reader_name(), reads),
            None => captures.keeps().detach(captures.store(), &own),
        }
    }
}

/// Whether the data that a decoding did not read waits for the decoder after it ended as `how` says: it failed, which a
/// rule takes for a decoder that hangs, or it begins again.
pub(super) fn waits_on(how: &How) -> bool {
    match how {
        How::Failed(_) | How::Changed | How::Withdrawn => true,
        How::Done | How::Cancelled | How::Moved | How::Over => false,
    }
}
