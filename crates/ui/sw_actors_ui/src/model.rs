//! What the panel shows, read through the command API, and the commands it sends: every one through the gate on
//! the app's own connection, as the person at the window.

use std::future::Future;
use std::sync::Arc;
use sw_api::ScopewrightDyn;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{
    ActorId, ActorInfoOwned, AnswerOwned, ApprovalId, ApprovalOwned, GrantId, GrantOwned, PolicyOwned, SessionTime,
};
use wire_weaver::CallContext;

/// The command API the panel calls: `sw_commands`' root behind its gate.
pub type Api = Arc<dyn ScopewrightDyn + Send + Sync>;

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
