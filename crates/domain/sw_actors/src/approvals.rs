//! Approvals: calls held until a person answers, the wait runs out or the caller gives up.

use crate::kept::Scope;
use crate::project::ProjectKey;
use crate::refusals::Question;
use crate::registry::Connection;
use crate::ruling::clipped;
use futures_channel::oneshot;
use sw_actors_api::{APPROVALS_MAX, ActorsError};
use sw_api_types::{
    APPROVALS_OPEN_MAX, ARGS_TEXT_MAX, ActorId, ApprovalId, ApprovalOwned, ApprovalStateOwned, DeviceMatchOwned, Effects, GrantId, NotKept,
    SESSION_NAME_MAX, SessionTime,
};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// How a held call was settled; the gate turns it into its verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settled {
    /// A person approved; the call runs on their authority.
    Approved {
        /// The person who approved.
        by: ActorId,
        /// The grant made with the answer, if any.
        grant: Option<GrantId>,
    },
    /// A person refused.
    Refused {
        /// The person who refused.
        by: ActorId,
        /// Their name, for the denial text.
        name: String,
        /// Their reason.
        why: String,
    },
    /// The wait ran out before an answer.
    Expired,
    /// The caller was stopped, or left, while the call waited.
    Stopped,
    /// The role got another device than the one the call was for.
    DeviceMoved,
    /// The project the call was for closed.
    ProjectClosed,
}

/// The answer to a held call, awaited by the gate; dropping it withdraws nothing by itself.
pub type Waiter = oneshot::Receiver<Settled>;

struct Held {
    approval: ApprovalOwned,
    /// The connection the held call came on.
    connection: Connection,
    /// The project it is for; `None` for a call for none.
    project: Option<ProjectKey>,
    /// What a grant made with the answer covers: the call's device and the effects that asked.
    device: DeviceMatchOwned,
    /// The hub's key of that device.
    key: Option<String>,
    asked: Effects,
    /// For whom and what a yes for always is kept, or why it is not.
    scope: Result<Scope, NotKept>,
    question: Question,
    reply: Option<oneshot::Sender<Settled>>,
}

impl Held {
    fn taken(&self) -> Taken {
        Taken {
            actor: self.approval.actor,
            project: self.project,
            name: self.approval.project.clone(),
            device: self.device.clone(),
            key: self.key.clone(),
            asked: self.asked,
            scope: self.scope.clone(),
            each_time: self.approval.grants.is_none(),
            question: self.question.clone(),
            put: self.approval.asked,
        }
    }
}

/// What [Approvals::open] needs to know of the call.
pub(crate) struct Opening {
    pub(crate) approval: ApprovalOwned,
    pub(crate) connection: Connection,
    pub(crate) project: Option<ProjectKey>,
    pub(crate) device: DeviceMatchOwned,
    pub(crate) key: Option<String>,
    pub(crate) asked: Effects,
    pub(crate) scope: Result<Scope, NotKept>,
    pub(crate) question: Question,
}

/// An approval taken out of its pending state, with what a grant made from it covers.
pub(crate) struct Taken {
    pub(crate) actor: ActorId,
    /// The project a grant made from it counts in, and its name.
    pub(crate) project: Option<ProjectKey>,
    pub(crate) name: MaxLen<String, SESSION_NAME_MAX>,
    pub(crate) device: DeviceMatchOwned,
    pub(crate) key: Option<String>,
    pub(crate) asked: Effects,
    /// For whom and what a yes for always is kept, or why it is not.
    pub(crate) scope: Result<Scope, NotKept>,
    /// No grant can be made from it: such a call asks each time.
    pub(crate) each_time: bool,
    pub(crate) question: Question,
    /// When the person was asked.
    pub(crate) put: SessionTime,
}

/// The pending approvals and the last [APPROVALS_MAX] settled ones.
#[derive(Default)]
pub(crate) struct Approvals {
    held: Vec<Held>,
    last_id: u32,
    /// The approvals opened or settled since [Approvals::take_moved].
    moved: Vec<ApprovalId>,
}

impl Approvals {
    /// Opens an approval; `None` when its actor already has [APPROVALS_OPEN_MAX] open.
    pub(crate) fn open(&mut self, opening: Opening, now: SessionTime) -> Option<(ApprovalId, Waiter)> {
        self.expire_due(now);
        let actor = opening.approval.actor;
        if self.pending().filter(|h| h.approval.actor == actor).count() >= APPROVALS_OPEN_MAX {
            return None;
        }
        self.last_id += 1;
        let id = ApprovalId(self.last_id);
        let (reply, waiter) = oneshot::channel();
        let mut approval = opening.approval;
        approval.id = id;
        approval.state = ApprovalStateOwned::Pending;
        self.held.push(Held {
            approval,
            connection: opening.connection,
            project: opening.project,
            device: opening.device,
            key: opening.key,
            asked: opening.asked,
            scope: opening.scope,
            question: opening.question,
            reply: Some(reply),
        });
        self.forget_settled();
        self.moved.push(id);
        Some((id, waiter))
    }

    /// The approvals opened or settled since the last call.
    pub(crate) fn take_moved(&mut self) -> Vec<ApprovalId> {
        std::mem::take(&mut self.moved)
    }

    /// Settles a pending approval: its state becomes `state` and the waiting call hears `settled`.
    pub(crate) fn settle(&mut self, id: ApprovalId, state: ApprovalStateOwned, settled: Settled) -> Result<Taken, ActorsError> {
        let held = self.held.iter_mut().find(|h| h.approval.id == id).ok_or(ActorsError::UnknownApproval)?;
        if held.approval.state != ApprovalStateOwned::Pending {
            return Err(ActorsError::NotPending);
        }
        held.approval.state = state;
        shorten(&mut held.approval);
        if let Some(reply) = held.reply.take() {
            // The gate may have gone already (its caller dropped the call); nobody is left to hear it then.
            reply.send(settled).ok();
        }
        let taken = held.taken();
        self.moved.push(id);
        Ok(taken)
    }

    /// What a grant made from a pending approval would cover; refused while the approval does not show all of the
    /// call, as nobody can say yes to what they cannot read.
    pub(crate) fn approvable(&self, id: ApprovalId) -> Result<Taken, ActorsError> {
        let held = self.held.iter().find(|h| h.approval.id == id).ok_or(ActorsError::UnknownApproval)?;
        if held.approval.state != ApprovalStateOwned::Pending {
            return Err(ActorsError::NotPending);
        }
        if held.approval.args_hidden != Bytes::new(0) {
            return Err(ActorsError::NotWhole);
        }
        Ok(held.taken())
    }

    /// Settles the approval as expired if it is still pending.
    pub(crate) fn expire(&mut self, id: ApprovalId) {
        self.settle(id, ApprovalStateOwned::Expired, Settled::Expired).ok();
    }

    /// Settles the approval as withdrawn if it is still pending: its caller gave up. Gives its question and when it was put.
    pub(crate) fn withdraw(&mut self, id: ApprovalId) -> Option<(Question, SessionTime)> {
        let taken = self.settle(id, ApprovalStateOwned::Withdrawn, Settled::Stopped).ok()?;
        Some((taken.question, taken.put))
    }

    /// The pending approvals of the calls that came on `connection`, or that `actors` made.
    pub(crate) fn pending_of(&self, connection: Connection, actors: &[ActorId]) -> Vec<ApprovalId> {
        let is_meant = |h: &&Held| h.connection == connection || actors.contains(&h.approval.actor);
        self.pending().filter(is_meant).map(|h| h.approval.id).collect()
    }

    /// Ends every pending approval of `actor`: it was stopped or silenced.
    pub(crate) fn end_actor(&mut self, actor: ActorId, state: &ApprovalStateOwned) {
        let ids: Vec<ApprovalId> = self.pending().filter(|h| h.approval.actor == actor).map(|h| h.approval.id).collect();
        for id in ids {
            self.settle(id, state.clone(), Settled::Stopped).ok();
        }
    }

    /// Withdraws every pending approval of a call on `role` for another device than the one of `key`; for any device
    /// with `None`.
    pub(crate) fn end_role(&mut self, role: &str, key: Option<&str>) {
        self.withdraw_where(&Settled::DeviceMoved, |h| {
            let on_role = h.approval.role.as_ref().is_some_and(|r| r.0.as_str() == role);
            on_role && (key.is_none() || h.key.as_deref() != key)
        });
    }

    /// Withdraws every pending approval of a call for `project`, which closes.
    pub(crate) fn end_project(&mut self, project: ProjectKey) {
        self.withdraw_where(&Settled::ProjectClosed, |h| h.project == Some(project));
    }

    fn withdraw_where(&mut self, settled: &Settled, ends: impl Fn(&Held) -> bool) {
        let ids: Vec<ApprovalId> = self.pending().filter(|h| ends(h)).map(|h| h.approval.id).collect();
        for id in ids {
            self.settle(id, ApprovalStateOwned::Withdrawn, settled.clone()).ok();
        }
    }

    /// Approvals newest first, at most [APPROVALS_MAX].
    pub(crate) fn list(&mut self, actor: Option<ActorId>, pending_only: bool, now: SessionTime) -> Vec<ApprovalOwned> {
        self.expire_due(now);
        self.held
            .iter()
            .rev()
            .filter(|h| actor.is_none_or(|a| h.approval.actor == a))
            .filter(|h| !pending_only || h.approval.state == ApprovalStateOwned::Pending)
            .take(APPROVALS_MAX)
            .map(|h| h.approval.clone())
            .collect()
    }

    /// Settles as expired every pending approval whose time is up, whether or not its gate still waits.
    pub(crate) fn expire_due(&mut self, now: SessionTime) {
        let due: Vec<ApprovalId> = self.pending().filter(|h| h.approval.expires <= now).map(|h| h.approval.id).collect();
        for id in due {
            self.expire(id);
        }
    }

    /// Drops the oldest settled approvals past [APPROVALS_MAX].
    fn forget_settled(&mut self) {
        let settled = self.held.iter().filter(|h| h.approval.state != ApprovalStateOwned::Pending).count();
        let mut excess = settled.saturating_sub(APPROVALS_MAX);
        self.held.retain(|h| {
            let drop = excess > 0 && h.approval.state != ApprovalStateOwned::Pending;
            if drop {
                excess -= 1;
            }
            !drop
        });
    }

    fn pending(&self) -> impl Iterator<Item = &Held> {
        self.held.iter().filter(|h| h.approval.state == ApprovalStateOwned::Pending)
    }
}

/// Keeps of a settled call's arguments what its act keeps too: the approvals stay for long, and nobody answers them.
fn shorten(approval: &mut ApprovalOwned) {
    let text = approval.args.as_str();
    if text.len() <= ARGS_TEXT_MAX {
        return;
    }
    let kept = clipped(text, ARGS_TEXT_MAX);
    let cut = u32::try_from(text.len() - kept.len()).unwrap_or(u32::MAX);
    approval.args_hidden = approval.args_hidden.saturating_add(Bytes::new(cut));
    approval.args = MaxLen::new(kept).expect("shorter than before");
}

#[cfg(test)]
mod tests {
    use super::{Approvals, Connection, Opening, Question, Settled};
    use crate::refusals::Asker;
    use crate::tests::{agent, at, person, role};
    use sw_actors_api::ActorsError;
    use sw_api_types::{
        APPROVALS_OPEN_MAX, ApprovalId, ApprovalOwned, ApprovalStateOwned, DeviceMatchOwned, Effects, KeepsOwned, NotKept, SessionId,
    };
    use ww_api::prelude::MaxLen;
    use ww_si::Bytes;

    fn opening(expires: i64) -> Opening {
        let approval = ApprovalOwned {
            id: ApprovalId(0),
            actor: agent().id,
            path: MaxLen::new("devices.pw0.plug.vbus_cycle".to_owned()).expect("short"),
            args: MaxLen::new("off_ms: 500".to_owned()).expect("short"),
            args_hidden: Bytes::new(0),
            effects: Effects::ACTUATE,
            role: Some(role("pw0")),
            device: None,
            session: Some(SessionId(1)),
            project: MaxLen::new("bench".to_owned()).expect("short"),
            asked: at(0),
            expires: at(expires),
            state: ApprovalStateOwned::Pending,
            grants: Some(Effects::ACTUATE),
            instructions: MaxLen::new(Vec::new()).expect("none"),
            reads: None,
            once: false,
            runs_on: None,
            keeps: KeepsOwned::Not { why: NotKept::NoAgent },
            says: MaxLen::default(),
        };
        Opening {
            approval,
            connection: Connection(7),
            project: None,
            device: DeviceMatchOwned::Role(role("pw0")),
            key: None,
            asked: Effects::ACTUATE,
            scope: Err(NotKept::NoAgent),
            question: Question {
                asker: Asker::NoTile,
                path: "devices.pw0.plug.vbus_cycle".to_owned(),
            },
        }
    }

    #[test]
    fn an_answer_reaches_the_waiting_call_once() {
        let mut approvals = Approvals::default();
        let (id, mut waiter) = approvals.open(opening(100), at(0)).expect("opened");
        let approved = Settled::Approved { by: person().id, grant: None };
        let state = ApprovalStateOwned::Approved { by: person().id, grant: None };
        approvals.settle(id, state.clone(), approved.clone()).map(|_| ()).expect("pending");
        assert_eq!(waiter.try_recv().expect("sent"), Some(approved));
        let again = approvals.settle(id, state, Settled::Expired).map(|_| ());
        assert_eq!(again, Err(ActorsError::NotPending));
        assert_eq!(approvals.list(None, true, at(1)), vec![], "nothing pending");
    }

    #[test]
    fn a_due_approval_expires_when_looked_at() {
        let mut approvals = Approvals::default();
        let (id, mut waiter) = approvals.open(opening(100), at(0)).expect("opened");
        assert_eq!(approvals.list(None, true, at(99)).len(), 1);
        let listed = approvals.list(None, false, at(100));
        assert_eq!(listed.first().map(|a| (a.id, a.state.clone())), Some((id, ApprovalStateOwned::Expired)));
        assert_eq!(waiter.try_recv().expect("sent"), Some(Settled::Expired));
    }

    #[test]
    fn one_actor_holds_a_bounded_number_of_open_approvals() {
        let mut approvals = Approvals::default();
        for _ in 0..APPROVALS_OPEN_MAX {
            assert!(approvals.open(opening(100), at(0)).is_some());
        }
        assert!(approvals.open(opening(100), at(0)).is_none(), "one more is refused");
        approvals.end_actor(agent().id, &ApprovalStateOwned::Withdrawn);
        assert!(approvals.open(opening(100), at(0)).is_some(), "room again");
    }

    #[test]
    fn the_list_is_newest_first_and_bounded() {
        let mut approvals = Approvals::default();
        for _ in 0..(sw_actors_api::APPROVALS_MAX + 3) {
            let (id, _waiter) = approvals.open(opening(100), at(0)).expect("opened");
            approvals.withdraw(id);
        }
        let listed = approvals.list(None, false, at(0));
        assert_eq!(listed.len(), sw_actors_api::APPROVALS_MAX);
        assert!(listed.windows(2).all(|w| w[0].id.0 > w[1].id.0), "newest first");
    }
}
