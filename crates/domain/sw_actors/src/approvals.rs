//! Approvals: calls held until a person answers, the wait runs out or the caller gives up.

use crate::registry::Connection;
use futures_channel::oneshot;
use sw_actors_api::{APPROVALS_MAX, ActorsError};
use sw_api_types::{
    APPROVALS_OPEN_MAX, ActorId, ApprovalId, ApprovalOwned, ApprovalStateOwned, DeviceMatchOwned, Effects, GrantId, SessionTime,
};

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
}

/// The answer to a held call, awaited by the gate; dropping it withdraws nothing by itself.
pub type Waiter = oneshot::Receiver<Settled>;

struct Held {
    approval: ApprovalOwned,
    /// The connection the held call came on.
    connection: Connection,
    /// What a grant made with the answer covers: the call's device and the effects that asked.
    device: DeviceMatchOwned,
    asked: Effects,
    reply: Option<oneshot::Sender<Settled>>,
}

/// What [Approvals::open] needs to know of the call.
pub(crate) struct Opening {
    pub(crate) approval: ApprovalOwned,
    pub(crate) connection: Connection,
    pub(crate) device: DeviceMatchOwned,
    pub(crate) asked: Effects,
}

/// An approval taken out of its pending state, with what a grant made from it covers.
pub(crate) struct Taken {
    pub(crate) actor: ActorId,
    pub(crate) device: DeviceMatchOwned,
    pub(crate) asked: Effects,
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
            device: opening.device,
            asked: opening.asked,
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
        if let Some(reply) = held.reply.take() {
            // The gate may have gone already (its caller dropped the call); nobody is left to hear it then.
            reply.send(settled).ok();
        }
        let taken = Taken {
            actor: held.approval.actor,
            device: held.device.clone(),
            asked: held.asked,
        };
        self.moved.push(id);
        Ok(taken)
    }

    /// What a grant made from a pending approval would cover.
    pub(crate) fn peek(&self, id: ApprovalId) -> Result<Taken, ActorsError> {
        let held = self.held.iter().find(|h| h.approval.id == id).ok_or(ActorsError::UnknownApproval)?;
        if held.approval.state != ApprovalStateOwned::Pending {
            return Err(ActorsError::NotPending);
        }
        Ok(Taken {
            actor: held.approval.actor,
            device: held.device.clone(),
            asked: held.asked,
        })
    }

    /// Settles the approval as expired if it is still pending.
    pub(crate) fn expire(&mut self, id: ApprovalId) {
        self.settle(id, ApprovalStateOwned::Expired, Settled::Expired).ok();
    }

    /// Settles the approval as withdrawn if it is still pending: its caller gave up.
    pub(crate) fn withdraw(&mut self, id: ApprovalId) {
        self.settle(id, ApprovalStateOwned::Withdrawn, Settled::Stopped).ok();
    }

    /// Ends every pending approval of `actor`: it was stopped or left.
    pub(crate) fn end_actor(&mut self, actor: ActorId, state: &ApprovalStateOwned) {
        let ids: Vec<ApprovalId> = self.pending().filter(|h| h.approval.actor == actor).map(|h| h.approval.id).collect();
        for id in ids {
            self.settle(id, state.clone(), Settled::Stopped).ok();
        }
    }

    /// Settles every pending approval of a call that came on `connection` as `state`: the caller went away.
    pub(crate) fn end_connection(&mut self, connection: Connection, state: &ApprovalStateOwned) {
        let ids: Vec<ApprovalId> = self.pending().filter(|h| h.connection == connection).map(|h| h.approval.id).collect();
        for id in ids {
            self.settle(id, state.clone(), Settled::Stopped).ok();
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

#[cfg(test)]
mod tests {
    use super::{Approvals, Connection, Opening, Settled};
    use crate::tests::{agent, at, person, role};
    use sw_actors_api::ActorsError;
    use sw_api_types::{APPROVALS_OPEN_MAX, ApprovalId, ApprovalOwned, ApprovalStateOwned, DeviceMatchOwned, Effects};
    use ww_api::prelude::MaxLen;

    fn opening(expires: i64) -> Opening {
        let approval = ApprovalOwned {
            id: ApprovalId(0),
            actor: agent().id,
            path: MaxLen::new("devices.pw0.plug.vbus_cycle".to_owned()).expect("short"),
            args: MaxLen::new("off_ms: 500".to_owned()).expect("short"),
            effects: Effects::ACTUATE,
            role: Some(role("pw0")),
            asked: at(0),
            expires: at(expires),
            state: ApprovalStateOwned::Pending,
        };
        Opening {
            approval,
            connection: Connection(7),
            device: DeviceMatchOwned::Role(role("pw0")),
            asked: Effects::ACTUATE,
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
