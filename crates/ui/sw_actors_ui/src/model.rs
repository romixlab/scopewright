//! What the panel shows, read through the command API, and the commands it sends: every one through the gate on
//! the window's connection, as the person at it.

use crate::is_pending;
use std::future::Future;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{
    ActorId, ActorInfoOwned, AnswerOwned, ApprovalId, ApprovalOwned, GrantEnd, GrantId, GrantOwned, PolicyOwned, SessionTime,
};
use sw_api::sw_session_api::ChangeKind;
use sw_api::sw_view_api::Following;
use sw_panels::Failed;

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
    /// Whom the person follows in the project shown.
    pub(crate) following: Option<Following>,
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

/// A command the panel sends: of the actors area, and whom the view follows.
#[derive(Debug, Clone)]
pub(crate) enum Command {
    /// Answer an approval.
    Answer(ApprovalId, AnswerOwned),
    /// Stop one agent or tool, or every one with `None`.
    Stop(Option<ActorId>),
    /// Let an agent or a tool ask nothing.
    Silence(ActorId),
    /// Lift an actor's stop and its silence.
    Resume(ActorId),
    /// Let the view follow an agent or a tool, or no more.
    Follow(ActorId, bool),
    /// End a grant.
    Revoke(GrantId),
    /// Put a policy in force.
    SetPolicy(PolicyOwned),
}

/// What a finished call gives the panel.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the area.
    Read(Shown),
    /// A command ended; `what` says it in words for the notice.
    Sent {
        /// The command in words: "Stop claude-code#1".
        what: String,
        /// Why it failed.
        result: Result<(), String>,
        /// After a stop: how many yeses kept on this PC still count for the next agent.
        kept: usize,
    },
}

/// Reads the actors, the approvals, the grants, the policy and whom the view follows.
pub(crate) fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let area = api.actors();
        let actors = area.list(&cx).await?.into_inner();
        let all = ApprovalFilter { actor: None, pending: false };
        let approvals = area.approvals(&cx, all).await?.into_inner();
        let grants = area.grants(&cx).await?.into_inner();
        let policy = area.policy(&cx).await?;
        let following = api.view().following(&cx).await?;
        Ok(Done::Read(Shown { actors, approvals, grants, policy, following }))
    }
}

/// Sends `command`, said in words as `what`.
pub(crate) fn send(api: Caller, command: Command, what: String) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let area = api.actors();
        let is_stop = matches!(command, Command::Stop(_));
        let result = match command {
            Command::Answer(approval, answer) => area.answer(&cx, approval, answer).await.map_err(|e| e.to_string()),
            Command::Stop(actor) => area.stop(&cx, actor).await.map_err(|e| e.to_string()),
            Command::Silence(actor) => area.silence(&cx, actor).await.map_err(|e| e.to_string()),
            Command::Resume(actor) => area.resume(&cx, actor).await.map_err(|e| e.to_string()),
            Command::Follow(actor, on) => api.view().follow(&cx, actor, on).await.map_err(|e| e.to_string()),
            Command::Revoke(grant) => area.revoke(&cx, grant).await.map_err(|e| e.to_string()),
            Command::SetPolicy(policy) => area.set_policy(&cx, policy).await.map_err(|e| e.to_string()),
        };
        let kept = match result {
            // a list that does not read counts for nothing
            Ok(()) if is_stop => area.kept_grants(&cx).await.map_or(0, |kept| kept.grants.len()),
            _ => 0,
        };
        Ok(Done::Sent { what, result, kept })
    }
}
