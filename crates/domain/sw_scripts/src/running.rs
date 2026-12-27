//! What a run holds of the process while it goes on: its clock, its connection, and what is told at its end.

use super::{ScriptHost, ScriptedSession as _};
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
pub(super) struct TakesBack<H>(pub(super) Arc<H>, pub(super) Connection);

impl<H: ScriptHost> CleansUp for TakesBack<H> {
    fn cleans_up(&self, path: Option<&str>) {
        self.0.actors().cleans_up(self.1, path);
    }

    fn makes_safe(&self, path: &str, is_back: bool) {
        self.0.actors().makes_safe(self.1, path, is_back);
    }
}

/// The connection of a run; it leaves when this drops.
pub struct ScriptConnection<H: ScriptHost> {
    pub(super) host: Arc<H>,
    pub(super) caller: Connection,
}

impl<H: ScriptHost> ScriptConnection<H> {
    /// The connection the script's calls come on.
    pub fn connection(&self) -> Connection {
        self.caller
    }
}

impl<H: ScriptHost> Drop for ScriptConnection<H> {
    fn drop(&mut self) {
        self.host.actors().leave(self.caller);
    }
}

/// Tells the session that a run started, and that it ended when this drops.
pub struct Told<H: ScriptHost> {
    host: Arc<H>,
    session: SessionId,
}

impl<H: ScriptHost> Told<H> {
    /// Told to session `session` of `host`.
    pub fn new(host: &Arc<H>, session: SessionId) -> Self {
        Self { host: host.clone(), session }
    }

    fn note(&self) {
        if let Some(session) = self.host.session(self.session) {
            session.note(ChangeKind::Scripts);
        }
    }
}

impl<H: ScriptHost> Drop for Told<H> {
    fn drop(&mut self) {
        self.note();
    }
}
