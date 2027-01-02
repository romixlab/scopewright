//! Who looks at a shared project, and where: pointers, selections and the time shown, between the two ends of a link
//! (SHR-3).
//!
//! It is for the windows of this process alone and no part of the command API, so no agent and no script reads it. Nothing of
//! it is kept: a [Sharer](crate::Sharer) holds the newest of each person while the link lives. All times count from 1970, as
//! the sessions at the two ends have zeros of their own.

use crate::ports::onlookers::Look;
use crate::ports::onlookers::Onlooker;
use sw_api_types::SessionId;
use sw_session_host::lock::locked;

impl crate::commands::Commands {
    /// Tells the other ends of the links of `session` that this window looks at it so, in place of what was told before.
    pub fn tell_look(&self, session: SessionId, look: &Look) {
        let sharer = locked(&self.process.sharer).clone();
        if let Some(sharer) = sharer {
            sharer.look(session, look);
        }
    }

    /// Those at the other ends of the links of `session`, and where they look. Asked in every frame.
    pub fn onlookers(&self, session: SessionId) -> Vec<Onlooker> {
        let sharer = locked(&self.process.sharer).clone();
        sharer.map_or_else(Vec::new, |sharer| sharer.onlookers(session))
    }
}
