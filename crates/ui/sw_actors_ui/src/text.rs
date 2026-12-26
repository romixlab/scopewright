//! The panel's words for actors, effects, devices, decisions and times.

use std::time::Duration;
use sw_api::sw_api_types::{
    ActorId, ActorInfoOwned, ActorKind, ActorMatch, Decision, DeviceMatchOwned, Effects, Face, GrantEnd, SessionTime,
};
use ww_si::prefix::{Milli, Nano};
use ww_si::{Millis, Rounding};

/// The name of actor `id` among `actors`, or its id where it is not known.
pub(crate) fn actor_name(actors: &[ActorInfoOwned], id: ActorId) -> String {
    actors
        .iter()
        .find(|a| a.id == id)
        .map_or_else(|| format!("actor {:016x}", id.0), |a| sw_panels::shown_name(&a.name))
}

/// "person", "agent", "tool".
pub(crate) fn kind(kind: ActorKind) -> &'static str {
    match kind {
        ActorKind::Person => "person",
        ActorKind::Agent => "agent",
        ActorKind::Tool => "tool",
        ActorKind::Unknown(_) => "unknown kind",
    }
}

/// How an actor reaches the session, in words.
pub(crate) fn face(face: Face) -> &'static str {
    match face {
        Face::Ui => "the app's window",
        Face::Mcp => "MCP",
        Face::Script => "a script",
        Face::Remote => "a remote client",
        Face::Program => "a program's own connection",
        Face::Unknown(_) => "an unknown way",
    }
}

/// Which actors a rule matches, in words.
pub(crate) fn actor_match(actors: &[ActorInfoOwned], actor: ActorMatch) -> String {
    match actor {
        ActorMatch::Any => "anyone".to_owned(),
        ActorMatch::Kind(k) => format!("every {}", kind(k)),
        ActorMatch::One(id) => actor_name(actors, id),
        ActorMatch::Unknown(_) => "an unknown match".to_owned(),
    }
}

/// Which devices a rule or grant matches, in words.
pub(crate) fn device(device: &DeviceMatchOwned) -> String {
    match device {
        DeviceMatchOwned::Any => "any device".to_owned(),
        DeviceMatchOwned::App => "the app".to_owned(),
        DeviceMatchOwned::Role(role) => role.0.as_str().to_owned(),
        DeviceMatchOwned::Unknown(_) => "an unknown device match".to_owned(),
    }
}

/// A decision's name, "Allow", and what it does to a call.
pub(crate) fn decision(decision: Decision) -> (&'static str, &'static str) {
    match decision {
        Decision::Allow => ("Allow", "The call runs at once"),
        Decision::Ask => ("Ask", "The call waits until a person answers it here"),
        Decision::Refuse => ("Refuse", "The call is refused"),
        Decision::Unknown(_) => ("Unknown", "A decision this build does not know; it counts as Refuse"),
    }
}

/// What one effect means, for its tooltip.
pub(crate) fn effect_help(effect: Effects) -> &'static str {
    const HELP: [(Effects, &str); 9] = [
        (Effects::READ, "read: changes nothing"),
        (Effects::EDIT, "edit: changes state that can be undone or overwritten: a setpoint, a mode"),
        (Effects::PERSIST, "persist: writes non-volatile storage, survives a reboot"),
        (Effects::DESTRUCTIVE, "destructive: loses data: an erase, a factory reset"),
        (Effects::PERMANENT, "permanent: an irreversible hardware change: fuses, OTP"),
        (Effects::OUTBOUND, "outbound: reaches outside: sends on a bus, publishes"),
        (Effects::ACTUATE, "actuate: switches power or outputs, moves things"),
        (Effects::RESET, "reset: reboots the device or drops the link"),
        (Effects::JOB, "job: starts work that outlives the call"),
    ];
    HELP.iter()
        .find(|(bit, _)| *bit == effect)
        .map_or("an effect this build does not know: counts as destructive", |(_, help)| help)
}

/// When a grant ends, in words.
pub(crate) fn grant_end(ends: GrantEnd, now: SessionTime) -> String {
    match ends {
        GrantEnd::SessionEnd => "until the session ends".to_owned(),
        GrantEnd::Calls(n) => format!("for {n} calls"),
        GrantEnd::At(at) => format!("for {}", left(now, at)),
        GrantEnd::Unknown(_) => "until an end this build does not know".to_owned(),
    }
}

/// The time from `now` to `until` as minutes and seconds: "4:05"; "0:00" once past.
pub(crate) fn left(now: SessionTime, until: SessionTime) -> String {
    let span = until
        .checked_diff(now)
        .and_then(|span| span.to::<Nano, u64>())
        .map_or(Duration::ZERO, Duration::from);
    ve_basics::countdown(0, i64::try_from(span.as_secs()).unwrap_or(i64::MAX))
}

/// How long from `now` until `until` has come, rounded up; zero once past, and 49 days when it is further off.
pub(crate) fn wait(now: SessionTime, until: SessionTime) -> Millis<u32> {
    if until <= now {
        return Millis::new(0);
    }
    let wait = until.checked_diff(now).and_then(|span| span.to_rounded::<Milli, u32>(Rounding::Ceil));
    wait.unwrap_or(Millis::new(u32::MAX))
}

/// What a stop leaves: `kept` yeses for always, which count for the next agent.
pub(crate) fn still_kept(kept: usize) -> String {
    let answers = if kept == 1 {
        "1 answer still counts".to_owned()
    } else {
        format!("{kept} answers still count")
    };
    format!("Always on this PC: {answers} for the next agent. Settings, Agents lists what is kept and takes it back.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;

    #[test]
    fn the_name_of_an_actor_stays_on_one_line() {
        let named = ActorInfoOwned {
            id: ActorId(7),
            name: MaxLen::new("power\nAllowed by you\u{202e}".to_owned()).expect("a name"),
            kind: ActorKind::Tool,
            face: Face::Script,
            client: None,
            since: SessionTime::new(ww_si::Nanos::new(0)),
            stopped: false,
            silenced: false,
        };
        assert_eq!(actor_name(&[named], ActorId(7)), r"power\u{a}Allowed by you\u{202e}");
    }
}
