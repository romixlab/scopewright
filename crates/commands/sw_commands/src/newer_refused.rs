//! That a person asked for a project of a newer build, until the window offers the newer release (PLAT-8).

use crate::commands::Commands;
#[cfg(not(target_arch = "wasm32"))]
use crate::process::Process;
use std::sync::atomic::Ordering;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_api::SessionError;
#[cfg(not(target_arch = "wasm32"))]
use wire_weaver::call::CallError;

impl Commands {
    /// Whether a person was refused a project of a newer build since the last call: the window then offers the newer
    /// release.
    pub fn take_newer_refused(&self) -> bool {
        self.process.newer_refused.swap(false, Ordering::AcqRel)
    }
}

#[cfg(feature = "test-support")]
impl Commands {
    /// As after a person's refused open of a project of a newer build, for a test of what the window offers.
    pub fn refuse_newer(&self) {
        self.process.newer_refused.store(true, Ordering::Release);
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Process {
    /// Keeps that a caller of `kind` was refused a project of a newer build, where `error` says so; a person's alone,
    /// as an agent or a script is told in its answer.
    pub(crate) fn note_newer(&self, kind: sw_api_types::ActorKind, error: &CallError<SessionError>) {
        let is_newer = matches!(error, CallError::Api(SessionError::NewerProject { .. }));
        if kind == sw_api_types::ActorKind::Person && is_newer {
            self.newer_refused.store(true, Ordering::Release);
        }
    }
}
