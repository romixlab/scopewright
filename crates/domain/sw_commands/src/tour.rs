//! What the run of a stretch changes of the tiles, put back once play leaves it, and the caption of a tour.
// TODO(SCR-13): nothing is put back yet, and nobody sets a caption.

use crate::process::Process;
use crate::state::Session;
use sw_api_types::{ActorId, EntryRef};
use sw_view_api::CaptionOwned;

/// Takes that the run of `actor` entered the stretch `entry` of `session`.
pub(crate) const fn began(_process: &Process, _session: &Session, _entry: EntryRef, _actor: ActorId) {}

/// Takes that play left the stretch `entry` of `session`.
pub(crate) const fn ended(_process: &Process, _session: &Session, _entry: EntryRef) {}

/// The caption of `session` now.
pub(crate) const fn caption(_session: &Session) -> Option<CaptionOwned> {
    None
}
