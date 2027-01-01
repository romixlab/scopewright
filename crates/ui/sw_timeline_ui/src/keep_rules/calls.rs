//! What the person does with a keep rule (REC-27), as commands of the session: an agent over MCP can do the same.

use std::future::Future;
use sw_api::Caller;
use sw_api::sw_session_api::{KeepRuleOwned, KeepRules as _};
use sw_api_types::TrackId;
use sw_panels::Failed;

/// A change of a track's rule.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Call {
    /// `session.keep_rules.set`.
    Set(TrackId, KeepRuleOwned),
    /// `session.keep_rules.clear`.
    Clear(TrackId),
}

/// Calls `call` on `api` as the person at the window.
pub(super) fn send(api: Caller, call: Call) -> impl Future<Output = Result<(), Failed>> + Send + 'static {
    async move {
        let (cx, session) = (api.cx(), api.session());
        match call {
            Call::Set(track, rule) => session.keep_rules().set(&cx, track, rule).await.map_err(Failed::from),
            Call::Clear(track) => session.keep_rules().clear(&cx, track).await.map_err(Failed::from),
        }
    }
}
