//! What a run holds of the process while it goes on: its clock, its connection, and what is told at its end.

use crate::Commands;
use crate::process::Process;
use std::sync::Arc;
use sw_actors::Connection;
use sw_api_types::{SessionId, SessionTime};
use sw_script::{CleansUp, Time};
use sw_session_api::ChangeKind;
use sw_session_host::Clock;
use wire_weaver::call::BoxFuture;

/// The session's clock as a run waits on it.
pub(super) struct ScriptTime(pub(super) Arc<dyn Clock>);

impl Time for ScriptTime {
    fn now(&self) -> SessionTime {
        self.0.now()
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        self.0.sleep_until(at)
    }
}

/// Tells the actors which calls of the script on this connection take back what its run did.
pub(super) struct TakesBack(pub(super) Arc<Process>, pub(super) Connection);

impl CleansUp for TakesBack {
    fn cleans_up(&self, path: Option<&str>) {
        self.0.actors.cleans_up(self.1, path);
    }

    fn makes_safe(&self, path: &str, is_back: bool) {
        self.0.actors.makes_safe(self.1, path, is_back);
    }
}

/// The connection of a run; it leaves when this drops.
pub(super) struct ScriptConnection(pub(super) Commands);

impl Drop for ScriptConnection {
    fn drop(&mut self) {
        self.0.process.actors.leave(self.0.caller);
    }
}

/// Tells the session that a run started, and that it ended when this drops.
pub(crate) struct Told {
    process: Arc<Process>,
    session: SessionId,
}

impl Told {
    pub(crate) fn new(process: &Arc<Process>, session: SessionId) -> Self {
        Self { process: process.clone(), session }
    }

    fn note(&self) {
        if let Some(session) = self.process.with_sessions(|sessions| sessions.get(self.session).cloned()) {
            session.note(ChangeKind::Scripts);
        }
    }
}

impl Drop for Told {
    fn drop(&mut self) {
        self.note();
    }
}
