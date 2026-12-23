//! What a script may do: the rights of whoever started it, never more.

use super::{AGENT, agent, at, bench, cycle, refusal};
use crate::{Actors, Call, Connection, JoinError, Refusal, Ruling, Trust};
use sw_api_types::{AnswerOwned, DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned};

const SCRIPT: Connection = Connection(40);

fn script(actors: &Actors, of: Connection, trust: Trust) {
    actors.join_script(SCRIPT, of, ("power", trust), at(1)).expect("the script joins");
}

fn allowed(ruling: &Ruling) -> bool {
    matches!(ruling, Ruling::Allow { .. })
}

fn held(ruling: &Ruling) -> bool {
    matches!(ruling, Ruling::Held { .. })
}

#[test]
fn a_persons_script_asks_only_for_what_the_person_did_not_see() {
    let actors = bench();
    script(&actors, Connection::LOCAL, Trust::Listed(vec!["devices.pw0.plug.vbus_cycle".to_owned()]));
    assert!(allowed(&actors.rule(&cycle(SCRIPT), at(2))), "the person saw it");
    let other = Call { path: "devices.pw0.plug.vbus_off", ..cycle(SCRIPT) };
    assert!(held(&actors.rule(&other, at(2))), "a risky call the check did not list asks");
    let read = Call {
        path: "devices.pw0.info",
        effects: Effects::READ,
        ..cycle(SCRIPT)
    };
    assert!(allowed(&actors.rule(&read, at(2))), "a read never asks");
}

#[test]
fn a_person_chooses_to_be_asked_always_or_never() {
    let actors = bench();
    script(&actors, Connection::LOCAL, Trust::Every);
    assert!(allowed(&actors.rule(&cycle(SCRIPT), at(2))));
    actors.leave(SCRIPT);
    script(&actors, Connection::LOCAL, Trust::Asks);
    assert!(held(&actors.rule(&cycle(SCRIPT), at(3))));
}

#[test]
fn an_agents_script_has_the_agents_rights_and_grants() {
    let actors = bench();
    script(&actors, AGENT, Trust::Every);
    assert!(held(&actors.rule(&cycle(SCRIPT), at(2))), "the trust of a person says nothing for an agent's");
    let spec = GrantSpecOwned {
        actor: agent().id,
        device: DeviceMatchOwned::Any,
        effects: Effects::ACTUATE,
        ends: GrantEnd::SessionEnd,
    };
    actors.grant(Connection::LOCAL, spec, at(3)).expect("granted");
    assert!(allowed(&actors.rule(&cycle(SCRIPT), at(4))), "the agent's grant covers its script");
    actors.stop(Connection::LOCAL, Some(agent().id)).expect("stopped");
    assert_eq!(refusal(actors.rule(&cycle(SCRIPT), at(5))), Refusal::Stopped, "it stops with its agent");
}

#[test]
fn a_grant_given_to_a_script_is_not_its_agents() {
    let actors = bench();
    script(&actors, AGENT, Trust::Asks);
    let Ruling::Held { actor, approval, .. } = actors.rule(&cycle(SCRIPT), at(2)) else {
        panic!("held")
    };
    assert_eq!(actors.acts_for(actor), Some(agent().id), "its question shows where the agent's do");
    actors
        .answer(Connection::LOCAL, approval, AnswerOwned::Grant { ends: GrantEnd::SessionEnd }, at(3))
        .expect("answered");
    assert!(allowed(&actors.rule(&cycle(SCRIPT), at(4))));
    assert!(held(&actors.rule(&cycle(AGENT), at(4))), "the agent asks for its own calls");
}

#[test]
fn no_script_makes_a_permanent_change() {
    for of in [Connection::LOCAL, AGENT] {
        let actors = bench();
        script(&actors, of, Trust::Every);
        let permanent = Call { effects: Effects::PERMANENT, ..cycle(SCRIPT) };
        assert_eq!(refusal(actors.rule(&permanent, at(2))), Refusal::Policy { effects: Effects::PERMANENT });
    }
}

#[test]
fn no_script_starts_another() {
    let actors = bench();
    script(&actors, Connection::LOCAL, Trust::Every);
    let nested = actors.join_script(Connection(41), SCRIPT, ("two", Trust::Every), at(2));
    assert_eq!(nested, Err(JoinError::IsAScript));
}

#[test]
fn a_call_without_declared_effects_counts_as_destructive() {
    let actors = bench();
    script(&actors, Connection::LOCAL, Trust::Listed(Vec::new()));
    let undeclared = Call { effects: Effects::NONE, ..cycle(SCRIPT) };
    assert!(held(&actors.rule(&undeclared, at(2))));
}
