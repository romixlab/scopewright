//! What the panel shows, read through the command API, and the commands it sends: every one through the gate on
//! the app's own connection, as the person at the window.

use crate::is_pending;
use std::future::Future;
use std::sync::Arc;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{
    ActorId, ActorInfoOwned, AnswerOwned, ApprovalId, ApprovalOwned, GrantEnd, GrantId, GrantOwned, PolicyOwned, SessionTime,
};
use sw_api::sw_session_api::ChangeKind;
use sw_panels::Api;
use wire_weaver::CallContext;

/// The session clock: what the panel counts an approval's time left from.
pub type Now = Arc<dyn Fn() -> SessionTime + Send + Sync>;

/// One read of the actors area.
#[derive(Debug, Clone)]
pub(crate) struct Shown {
    /// The connected actors, the person first.
    pub(crate) actors: Vec<ActorInfoOwned>,
    /// Every approval kept, newest first.
    pub(crate) approvals: Vec<ApprovalOwned>,
    /// The grants in force.
    pub(crate) grants: Vec<GrantOwned>,
    /// The policy in force.
    pub(crate) policy: PolicyOwned,
}

impl Shown {
    /// When the next call that waits or grant runs out, which is no change until the area is read then.
    pub(crate) fn next_end(&self) -> Option<SessionTime> {
        let calls = self.approvals.iter().filter(|a| is_pending(&a.state)).map(|a| a.expires);
        let grants = self.grants.iter().filter_map(|grant| match grant.spec.ends {
            GrantEnd::At(end) => Some(end),
            GrantEnd::SessionEnd | GrantEnd::Calls(_) | GrantEnd::Unknown(_) => None,
        });
        calls.chain(grants).min()
    }
}

/// Whether `what` changed something the panel shows.
pub(crate) fn shows(what: &ChangeKind) -> bool {
    matches!(what, ChangeKind::Actors | ChangeKind::Approval(_) | ChangeKind::Grants)
}

/// A command of the actors area the panel sends.
#[derive(Debug, Clone)]
pub(crate) enum Command {
    /// Answer an approval.
    Answer(ApprovalId, AnswerOwned),
    /// Stop one agent or tool, or every one with `None`.
    Stop(Option<ActorId>),
    /// Lift an actor's stop.
    Resume(ActorId),
    /// End a grant.
    Revoke(GrantId),
    /// Put a policy in force.
    SetPolicy(PolicyOwned),
}

/// What a finished call gives the panel.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the area, or why it failed.
    Read(Result<Shown, String>),
    /// A command ended; `what` says it in words for the notice.
    Sent {
        /// The command in words: "Stop claude-code#1".
        what: String,
        /// Why it failed.
        result: Result<(), String>,
    },
}

/// Reads the actors, the approvals, the grants and the policy.
pub(crate) fn read(api: Api) -> impl Future<Output = Done> + Send + 'static {
    async move {
        let cx = CallContext::local();
        let area = api.actors();
        let shown = async {
            let actors = area.list(&cx).await.map_err(|e| e.to_string())?.into_inner();
            let all = ApprovalFilter { actor: None, pending: false };
            let approvals = area.approvals(&cx, all).await.map_err(|e| e.to_string())?.into_inner();
            let grants = area.grants(&cx).await.map_err(|e| e.to_string())?.into_inner();
            let policy = area.policy(&cx).await.map_err(|e| e.to_string())?;
            Ok(Shown { actors, approvals, grants, policy })
        };
        Done::Read(shown.await)
    }
}

/// Sends `command`, said in words as `what`.
pub(crate) fn send(api: Api, command: Command, what: String) -> impl Future<Output = Done> + Send + 'static {
    async move {
        let cx = CallContext::local();
        let area = api.actors();
        let result = match command {
            Command::Answer(approval, answer) => area.answer(&cx, approval, answer).await,
            Command::Stop(actor) => area.stop(&cx, actor).await,
            Command::Resume(actor) => area.resume(&cx, actor).await,
            Command::Revoke(grant) => area.revoke(&cx, grant).await,
            Command::SetPolicy(policy) => area.set_policy(&cx, policy).await,
        };
        Done::Sent { what, result: result.map_err(|e| e.to_string()) }
    }
}
