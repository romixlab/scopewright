//! A held call: it waits for a person's answer, at most until its approval expires.

use crate::gate::Asked;
use crate::marks;
use crate::process::Process;
use futures_channel::oneshot::Canceled;
use std::sync::Arc;
use sw_actors::{Settled, Waiter};
use sw_api_types::{ActorId, ApprovalId, Authority, OutcomeOwned, SessionTime};
use wire_weaver::Principal;
use wire_weaver::authorize::{Denied, Verdict};

/// A call the actors hold for a person's answer.
pub(crate) struct Held {
    pub(crate) actor: ActorId,
    pub(crate) approval: ApprovalId,
    pub(crate) expires: SessionTime,
    pub(crate) waiter: Waiter,
}

/// What ended the wait.
enum Woke {
    Settled(Result<Settled, Canceled>),
    Expired,
}

impl Woke {
    /// How the wait ended, as the log says it.
    const fn name(&self) -> &'static str {
        match self {
            Self::Settled(Ok(Settled::Approved { .. })) => "approved",
            Self::Settled(Ok(Settled::Refused { .. })) => "refused",
            Self::Settled(Ok(Settled::Expired)) | Self::Expired => "expired",
            Self::Settled(Ok(Settled::Stopped)) => "stopped",
            Self::Settled(Err(Canceled)) => "closed",
        }
    }
}

/// While armed, a wait given up by its caller: the approval is withdrawn and the act ends cancelled.
struct GivenUp {
    process: Arc<Process>,
    actor: ActorId,
    approval: ApprovalId,
    asked: Option<Asked>,
}

impl GivenUp {
    /// The call, no longer given up when this goes.
    fn disarm(mut self) -> Asked {
        self.asked.take().expect("disarmed once")
    }
}

impl Drop for GivenUp {
    fn drop(&mut self) {
        if let Some(asked) = self.asked.take() {
            marks::held("given up", self.process.clock.now() - asked.start, asked.path());
            self.process.actors.withdraw(self.approval);
            asked.ended(&self.process, self.actor, OutcomeOwned::Cancelled);
        }
    }
}

/// Waits for the answer to `held`, then lets the call run on the approver's authority or refuses it.
pub(crate) async fn wait(process: Arc<Process>, asked: Asked, held: Held) -> Verdict {
    let Held { actor, approval, expires, waiter } = held;
    let given_up = GivenUp { process: process.clone(), actor, approval, asked: Some(asked) };
    let sleep = process.clock.sleep_until(expires);
    let settled = async { Woke::Settled(waiter.await) };
    let expired = async {
        sleep.await;
        Woke::Expired
    };
    let woke = futures_lite::future::or(settled, expired).await;
    let asked = given_up.disarm();
    marks::held(woke.name(), process.clock.now() - asked.start, asked.path());
    let (outcome, why) = match woke {
        Woke::Settled(Ok(Settled::Approved { by, .. })) => {
            asked.bind(&process, actor, Some(by), Authority::Approval(approval));
            return Verdict::AllowFor(Principal(by.0));
        }
        Woke::Settled(Ok(Settled::Refused { name, why, .. })) => (OutcomeOwned::Denied, format!("refused by {name}: {why}")),
        Woke::Expired => {
            process.actors.expire(approval);
            (OutcomeOwned::TimedOut, String::from("no answer before the approval expired"))
        }
        Woke::Settled(Ok(Settled::Expired)) => (OutcomeOwned::TimedOut, String::from("the approval expired")),
        Woke::Settled(Ok(Settled::Stopped)) => (OutcomeOwned::Cancelled, String::from("the caller was stopped")),
        Woke::Settled(Err(Canceled)) => (OutcomeOwned::Cancelled, String::from("the approval was closed unanswered")),
    };
    asked.ended(&process, actor, outcome);
    Verdict::Deny(Denied::because(why))
}
