//! Entries armed for a recording that is made now.
// TODO(SCR-13): none of it yet.

use crate::area::{EntriesArea, Reply};
use crate::stage::TrackHost;
use std::sync::Arc;
use sw_actors::Connection;
use sw_session_host::refused_unbuilt;
use wire_weaver::CallContext;

/// The scripts of a project that a recording started.
#[derive(Debug, Default)]
pub(crate) struct Armed;

impl Armed {
    /// Forgets them: their runs were stopped.
    #[expect(clippy::unused_self, reason = "TODO(SCR-13): a recording starts none yet")]
    pub(crate) const fn stop(&self) {}
}

/// Whether the script of the caller may act on what it found now.
pub(crate) fn fire<H: TrackHost>(_area: &EntriesArea<'_, H>, _cx: &CallContext) -> Reply<bool> {
    refused_unbuilt!("scripts.entries.fire", None)
}

/// Takes that a recording of `session` began for `by`, or ended. The recording never waits for it.
pub const fn recording<H: TrackHost>(_host: &Arc<H>, _session: &Arc<H::Session>, _by: Connection, _is_on: bool) {}
