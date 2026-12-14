//! What the unit tests share: acts, their doers and times.

use crate::who::Doer;
use sw_api_types::{ActViewOwned, ActorId, ActorKind, Authority, Effects, OutcomeOwned, SessionTime, TimeRange};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// An act of `actor` at `at` ns, an instant.
pub(crate) fn act(actor: u64, at: i64) -> ActViewOwned {
    let at = SessionTime::new(Nanos::new(at));
    ActViewOwned {
        span: TimeRange { start: at, end: at },
        actor: ActorId(actor),
        approver: None,
        via: Authority::Policy,
        role: None,
        path: MaxLen::new("devices.pw0.plug.vbus_cycle".to_owned()).expect("short"),
        args: MaxLen::new(String::new()).expect("empty"),
        effects: Effects::ACTUATE,
        outcome: OutcomeOwned::Ok,
    }
}

/// An agent named `name`.
pub(crate) fn doer(name: &str) -> Doer<'_> {
    Doer { name, kind: ActorKind::Agent }
}

/// Every time of a session.
pub(crate) fn all() -> TimeRange {
    TimeRange {
        start: SessionTime::new(Nanos::new(0)),
        end: SessionTime::new(Nanos::new(i64::MAX)),
    }
}

/// Session time `nanos`.
pub(crate) fn at(nanos: i64) -> SessionTime {
    SessionTime::new(Nanos::new(nanos))
}

/// A tape name.
pub(crate) fn name(text: &str) -> MaxLen<String, { sw_api_types::TAPE_NAME_MAX }> {
    MaxLen::new(text.to_owned()).expect("a short name")
}
