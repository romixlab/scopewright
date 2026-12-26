//! Actors, policies by effect, grants and approvals: who may do what without asking.
//!
//! [ActorsApi] is the `actors` area of the command API root (`sw_api`). `sw_actors` does the work. Only a person
//! may write policies, grant, answer approvals or resume; any actor may revoke and stop.
#![cfg_attr(not(feature = "std"), no_std)]

use sw_api_types::{
    ActView, ActorId, ActorInfo, Answer, Approval, ApprovalId, Grant, GrantId, GrantSpec, KeptGrants, LimitError, LookupError, NotKept,
    Policy, TimeRange,
};
use ww_api::prelude::*;

/// Most actors listed.
pub const ACTORS_MAX: usize = 32;
/// Most grants listed.
pub const GRANTS_MAX: usize = 64;
/// Most approvals listed.
pub const APPROVALS_MAX: usize = 64;
/// Most acts one read returns.
pub const ACTS_MAX: usize = 200;

/// Commands on the actors of the process and what they may do.
#[ww_trait(local = "Actors")]
pub trait ActorsApi {
    /// The caller.
    #[effect(read)]
    fn me() -> Result<ActorInfo<'i>, ActorsError>;

    /// Every actor of the process, at most [ACTORS_MAX].
    #[effect(read)]
    fn list() -> MaxLen<RefVec<'i, ActorInfo<'i>>, ACTORS_MAX>;

    /// The policy in force.
    #[effect(read)]
    fn policy() -> Policy<'i>;

    /// Replaces the policy; a person only.
    #[effect(persist)]
    fn set_policy(policy: Policy<'i>) -> Result<(), ActorsError>;

    /// The grants in force, at most [GRANTS_MAX].
    #[effect(read)]
    fn grants() -> MaxLen<RefVec<'i, Grant<'i>>, GRANTS_MAX>;

    /// Grants an actor rights in the project its calls are for when they name none, until that closes; a person only.
    #[effect(edit)]
    fn grant(spec: GrantSpec<'i>) -> Result<GrantId, ActorsError>;

    /// Ends a grant. One kept on this PC only a person takes back.
    #[effect(edit)]
    fn revoke(grant: GrantId) -> Result<(), ActorsError>;

    /// Approvals, at most [APPROVALS_MAX], newest first.
    #[effect(read)]
    fn approvals(filter: ApprovalFilter) -> MaxLen<RefVec<'i, Approval<'i>>, APPROVALS_MAX>;

    /// Answers a pending approval; a person only.
    #[effect(edit)]
    fn answer(approval: ApprovalId, answer: Answer<'i>) -> Result<(), ActorsError>;

    /// Switches the stop on for an actor, or for every agent with `None`.
    #[effect(edit)]
    fn stop(actor: Option<ActorId>) -> Result<(), ActorsError>;

    /// Lifts the stop of an actor, its silence and the waits of its refused questions; a person only.
    #[effect(edit)]
    fn resume(actor: ActorId) -> Result<(), ActorsError>;

    /// Acts on hardware in a time range, oldest first.
    #[effect(read)]
    fn acts(range: TimeRange, actor: Option<ActorId>, limit: u16) -> Result<MaxLen<RefVec<'i, ActView<'i>>, ACTS_MAX>, ActorsError>;

    /// Silences an agent or a tool: its waiting calls are refused, and until resumed a call of it that would ask is
    /// refused without a question. What the policy or a grant allows still runs; a person only.
    #[effect(edit)]
    fn silence(actor: ActorId) -> Result<(), ActorsError>;

    /// The grants kept on this PC, which hold in every project until taken back with `revoke`; a person only.
    #[effect(read)]
    fn kept_grants() -> Result<KeptGrants<'i>, ActorsError>;
}

/// Which approvals to list.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct ApprovalFilter {
    /// Only those of this actor.
    pub actor: Option<ActorId>,
    /// Only those still pending.
    pub pending: bool,
}

/// Why an actors command failed.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum ActorsError {
    /// {lookup}
    Lookup {
        /// What was not found.
        lookup: LookupError,
    },
    /// {limit}
    Limit {
        /// The limit passed.
        limit: LimitError,
    },
    /// No such actor.
    UnknownActor,
    /// No such grant.
    UnknownGrant,
    /// No such approval.
    UnknownApproval,
    /// Only a person may do that.
    NotAPerson,
    /// The approval was already answered, expired or withdrawn.
    NotPending,
    /// A person cannot be stopped or silenced; that is for agents and tools.
    IsAPerson,
    /// Not all of the call's arguments are shown, so it can only be refused.
    NotWhole,
    /// The call asks each time, so no grant can be made with its answer.
    AsksEachTime,
    /// The actor has no project of its own now, and a grant counts in one: answer one of its calls with a grant.
    NoProject,
    /// The yes cannot be kept on this PC: {why}
    NotKept {
        /// Why.
        why: NotKept,
    },
}
ww_api::api_error!(ActorsError);

/// `Actors`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::ActorsApi, local_trait = "Actors");
}
#[cfg(feature = "local")]
pub use local::{Actors, ActorsDyn};
