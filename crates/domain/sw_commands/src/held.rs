//! A held call: it waits for a person's answer, at most until its approval expires.

use crate::gate::Asked;
use crate::marks;
use crate::process::Process;
use futures_channel::oneshot::Canceled;
use logweaver_marks::AsyncSpan;
use std::sync::Arc;
use sw_actors::{Settled, Waiter};
use sw_api_types::{ActorId, ApprovalId, Authority, OutcomeOwned, SessionTime};
use wire_weaver::Principal;
use wire_weaver::authorize::{Denied, Verdict};

/// Why a call ends whose role got another device before it ran.
pub(crate) const DEVICE_MOVED: &str = "the role has another device now than the one this call was for; call again for this one";

/// Why a call ends whose caller changed session before it ran.
pub(crate) const SESSION_MOVED: &str = "the caller is on another session now than the one this call was for; call again for this one";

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
            Self::Settled(Ok(Settled::DeviceMoved)) => "device moved",
            Self::Settled(Ok(Settled::SessionMoved)) => "session moved",
            Self::Settled(Err(Canceled)) => "closed",
        }
    }
}

/// While armed, a wait given up by its caller: the approval is withdrawn, the act ends cancelled, and the span of
/// the hold is dropped without an end (PLAT-16).
struct GivenUp {
    process: Arc<Process>,
    actor: ActorId,
    approval: ApprovalId,
    asked: Option<Asked>,
    span: Option<AsyncSpan>,
}

impl GivenUp {
    /// The call and its span, no longer given up when this goes.
    fn disarm(mut self) -> (Asked, AsyncSpan) {
        (self.asked.take().expect("disarmed once"), self.span.take().expect("disarmed once"))
    }
}

impl Drop for GivenUp {
    fn drop(&mut self) {
        if let Some(asked) = self.asked.take() {
            self.process.actors.withdraw(self.approval);
            asked.ended(&self.process, self.actor, OutcomeOwned::Cancelled);
        }
    }
}

/// While it lives, the script run of this actor, if it is one, says that it waits for a person.
struct Asks(Arc<Process>, ActorId);

impl Asks {
    fn new(process: &Arc<Process>, actor: ActorId) -> Self {
        process.scripts.runs.asks(actor, true);
        Self(process.clone(), actor)
    }
}

impl Drop for Asks {
    fn drop(&mut self) {
        self.0.scripts.runs.asks(self.1, false);
    }
}

/// Waits for the answer to `held`, then lets the call run on the approver's authority or refuses it.
pub(crate) async fn wait(process: Arc<Process>, asked: Asked, held: Held) -> Verdict {
    let Held { actor, approval, expires, waiter } = held;
    let span = marks::held(asked.path());
    let given_up = GivenUp {
        process: process.clone(),
        actor,
        approval,
        asked: Some(asked),
        span: Some(span),
    };
    let asks = Asks::new(&process, actor);
    let sleep = process.clock.sleep_until(expires);
    let settled = async { Woke::Settled(waiter.await) };
    let expired = async {
        sleep.await;
        Woke::Expired
    };
    let woke = futures_lite::future::or(settled, expired).await;
    drop(asks);
    let (asked, span) = given_up.disarm();
    marks::held_ended(span, woke.name());
    let (outcome, why) = match woke {
        Woke::Settled(Ok(Settled::Approved { .. })) if !asked.stays(&process) => (OutcomeOwned::Cancelled, String::from(SESSION_MOVED)),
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
        Woke::Settled(Ok(Settled::DeviceMoved)) => (OutcomeOwned::Cancelled, String::from(DEVICE_MOVED)),
        Woke::Settled(Ok(Settled::SessionMoved)) => (OutcomeOwned::Cancelled, String::from(SESSION_MOVED)),
        Woke::Settled(Err(Canceled)) => (OutcomeOwned::Cancelled, String::from("the approval was closed unanswered")),
    };
    asked.ended(&process, actor, outcome);
    Verdict::Deny(Denied::because(why))
}
