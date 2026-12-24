//! What a script's decoder adds to its session (DEC-6): it counts with what other scripts and agents add (SCR-1), so a
//! decoder that makes far more than it reads ends, and the recording goes on.
//!
//! What a decoder made still counts once it is detached or its text changed: the store hides such a run and keeps its
//! bytes.

use crate::state::Session;
use std::sync::Weak;
use sw_session::AddedBy;
use sw_session_host::lock::locked;
use ww_si::Count;
use ww_si::units::Byte;

/// Counts what a decoder is about to write in what scripts may add to `session`; says why it is refused.
pub(super) fn counting(session: Weak<Session>) -> impl FnMut(Count<Byte, u64>) -> Result<(), String> + Send + 'static {
    move |bytes| {
        // a decoder without its session is about to end
        let Some(session) = session.upgrade() else { return Ok(()) };
        let max = locked(&session.limits).added_max;
        session.tapes().count_added((AddedBy::Scripts, max), bytes).map_err(|full| full.to_string())
    }
}
