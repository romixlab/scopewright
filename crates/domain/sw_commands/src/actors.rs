//! `actors`: who is connected, the policy, grants, approvals, the stop switch and the acts on the Who track.

use crate::process::Process;
use std::sync::Arc;
use sw_actors::{Actors, Named};
use sw_actors_api::{ACTORS_MAX, ACTS_MAX, APPROVALS_MAX, ActorsError, ApprovalFilter, GRANTS_MAX};
use sw_api_types::{
    ActViewOwned, ActorId, ActorInfoOwned, AnswerOwned, ApprovalId, ApprovalOwned, GrantId, GrantOwned, GrantSpecOwned, KeptGrantsOwned,
    PolicyOwned, TimeRange,
};
use sw_session_host::calls::connection;
use sw_session_host::host::blocking;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// The name of the thread that reads and writes what is always allowed on this PC.
const KEPT_TASK: &str = "sw-kept-grants";

/// The `actors` area, as [Commands](crate::Commands) serves it.
pub struct ActorsArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> ActorsArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// Runs `work`, which reads or writes a file, on the actors, away from the thread that serves calls.
    async fn on_disk<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Actors) -> Result<T, ActorsError> + Send + 'static,
    ) -> Result<T, CallError<ActorsError>> {
        let actors = self.process.actors.clone();
        blocking(&*self.process.tasks, KEPT_TASK, move || work(&actors)).await?.map_err(CallError::Api)
    }
}

/// At most `MAX` of `items`, the first ones.
fn first<T, const MAX: usize>(mut items: Vec<T>) -> MaxLen<Vec<T>, MAX> {
    items.truncate(MAX);
    MaxLen::new(items).expect("truncated to MAX")
}

/// The actor that calls, with what it is, as `actors` knows it.
pub(crate) fn caller(actors: &Actors, cx: &CallContext) -> Result<ActorInfoOwned, Error> {
    actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))
}

impl sw_actors_api::Actors for ActorsArea<'_> {
    async fn me(&self, cx: &CallContext) -> Result<ActorInfoOwned, CallError<ActorsError>> {
        self.process.actors.me(connection(cx)).map_err(CallError::Api)
    }

    async fn list(&self, cx: &CallContext) -> Result<MaxLen<Vec<ActorInfoOwned>, ACTORS_MAX>, Error> {
        let seen = self.process.actors.seen_by(connection(cx));
        let mut actors = self.process.actors.list();
        actors.retain(|actor| seen.has(actor.id));
        Ok(first(actors))
    }

    async fn policy(&self, _cx: &CallContext) -> Result<PolicyOwned, Error> {
        Ok(self.process.actors.policy())
    }

    async fn set_policy(&self, cx: &CallContext, policy: PolicyOwned) -> Result<(), CallError<ActorsError>> {
        self.process.actors.set_policy(connection(cx), policy).map_err(CallError::Api)
    }

    async fn grants(&self, cx: &CallContext) -> Result<MaxLen<Vec<GrantOwned>, GRANTS_MAX>, Error> {
        let seen = self.process.actors.seen_by(connection(cx));
        let mut grants = self.process.actors.grants(self.process.clock.now());
        grants.retain(|grant| seen.has(grant.spec.actor));
        Ok(first(grants))
    }

    async fn grant(&self, cx: &CallContext, spec: GrantSpecOwned) -> Result<GrantId, CallError<ActorsError>> {
        let now = self.process.clock.now();
        // where the actor's calls go, not where the person looks
        let project = self.process.project_of(spec.actor, cx).ok_or(CallError::Api(ActorsError::NoProject))?;
        let name = project.info().name;
        let named = Named { key: project.key(), name: name.as_str() };
        self.process.actors.grant(connection(cx), (spec, named), now).map_err(CallError::Api)
    }

    async fn revoke(&self, cx: &CallContext, grant: GrantId) -> Result<(), CallError<ActorsError>> {
        let caller = connection(cx);
        if self.process.actors.is_kept(grant) {
            return self.on_disk(move |actors| actors.revoke(caller, grant)).await;
        }
        self.process.actors.revoke(caller, grant).map_err(CallError::Api)
    }

    async fn kept_grants(&self, cx: &CallContext) -> Result<KeptGrantsOwned, CallError<ActorsError>> {
        let caller = connection(cx);
        self.on_disk(move |actors| actors.kept_grants(caller)).await
    }

    async fn approvals(&self, cx: &CallContext, filter: ApprovalFilter) -> Result<MaxLen<Vec<ApprovalOwned>, APPROVALS_MAX>, Error> {
        let seen = self.process.actors.seen_by(connection(cx));
        let mut approvals = self.process.actors.approvals(filter, self.process.clock.now());
        approvals.retain(|approval| seen.has(approval.actor));
        if !self.process.is_person(connection(cx)) {
            // where a link leads, which of two files is there and how large it is, only the person is told
            for approval in approvals.iter_mut().filter(|approval| approval.reads.is_some()) {
                (approval.reads, approval.says) = (None, MaxLen::default());
            }
        }
        Ok(first(approvals))
    }

    async fn answer(&self, cx: &CallContext, approval: ApprovalId, answer: AnswerOwned) -> Result<(), CallError<ActorsError>> {
        let now = self.process.clock.now();
        let caller = connection(cx);
        if answer == AnswerOwned::Always {
            return self.on_disk(move |actors| actors.answer(caller, approval, answer, now)).await;
        }
        self.process.actors.answer(caller, approval, answer, now).map_err(CallError::Api)
    }

    async fn stop(&self, cx: &CallContext, actor: Option<ActorId>) -> Result<(), CallError<ActorsError>> {
        // the process hears of it and ends the scripts that may do no more
        self.process.actors.stop(connection(cx), actor).map_err(CallError::Api)
    }

    async fn resume(&self, cx: &CallContext, actor: ActorId) -> Result<(), CallError<ActorsError>> {
        self.process.actors.resume(connection(cx), actor).map_err(CallError::Api)
    }

    async fn silence(&self, cx: &CallContext, actor: ActorId) -> Result<(), CallError<ActorsError>> {
        self.process.actors.silence(connection(cx), actor).map_err(CallError::Api)
    }

    async fn acts(
        &self,
        cx: &CallContext,
        range: TimeRange,
        actor: Option<ActorId>,
        limit: u16,
    ) -> Result<MaxLen<Vec<ActViewOwned>, ACTS_MAX>, CallError<ActorsError>> {
        let limit = usize::from(limit).min(ACTS_MAX);
        Ok(first(self.process.session(cx)?.tapes().acts(range, actor, limit)))
    }
}
