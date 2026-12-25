//! Whom the wait of a refused question and the silence reach.

use super::{AGENT, agent, at, bench, cycle, person, refusal};
use crate::{Actors, Connection, Joining, Refusal, Ruling, Tile, Trust};
use sw_actors_api::ActorsError;
use sw_api_types::{ActorKind, AnswerOwned, Face};
use ww_api::prelude::MaxLen;

const SCRIPT: Connection = Connection(40);

fn held(ruling: &Ruling) -> bool {
    matches!(ruling, Ruling::Held { .. })
}

/// Has the call of `on` refused by the person at `seconds`.
fn refused(actors: &Actors, on: Connection, seconds: i64) {
    let Ruling::Held { approval, .. } = actors.rule(&cycle(on), at(seconds)) else {
        panic!("held at {seconds}")
    };
    let no = AnswerOwned::Refuse { why: MaxLen::new(String::new()).expect("short") };
    actors.answer(Connection::LOCAL, approval, no, at(seconds)).expect("answered");
}

#[test]
fn a_new_script_waits_as_its_agent() {
    let actors = bench();
    actors.join_script(SCRIPT, AGENT, ("one", Trust::Asks), at(1)).expect("it joins");
    refused(&actors, SCRIPT, 1);
    assert!(!held(&actors.rule(&cycle(AGENT), at(2))));
    actors.leave(SCRIPT);
    actors.join_script(SCRIPT, AGENT, ("two", Trust::Asks), at(2)).expect("it joins");
    assert!(!held(&actors.rule(&cycle(SCRIPT), at(3))));
}

#[test]
fn silence_on_a_scripts_question_holds_for_the_next_script() {
    let actors = bench();
    let script = actors.join_script(SCRIPT, AGENT, ("one", Trust::Asks), at(1)).expect("it joins");
    assert!(held(&actors.rule(&cycle(SCRIPT), at(1))));
    actors.silence(Connection::LOCAL, script).expect("silenced");
    actors.leave(SCRIPT);
    actors.join_script(SCRIPT, AGENT, ("two", Trust::Asks), at(2)).expect("it joins");
    assert!(!held(&actors.rule(&cycle(SCRIPT), at(3))), "the agent asks on through another script");
}

#[test]
fn the_persons_own_script_asks_again_when_let() {
    let actors = bench();
    let script = actors.join_script(SCRIPT, Connection::LOCAL, ("mine", Trust::Asks), at(1)).expect("it joins");
    refused(&actors, SCRIPT, 1);
    actors.resume(Connection::LOCAL, script).expect("the person lets it");
    assert!(held(&actors.rule(&cycle(SCRIPT), at(2))), "the person is kept from their own script");
}

#[test]
fn an_agent_of_another_tile_does_not_wait_for_the_last_ones_refusal() {
    let actors = bench();
    let claude = Joining {
        name: "Claude",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let (first, second) = (Connection(20), Connection(21));
    actors.join_named(first, (&claude, Tile::here(1)), at(0)).expect("it joins");
    refused(&actors, first, 1);
    actors.leave(first);
    actors.join_named(second, (&claude, Tile::here(2)), at(2)).expect("it joins");
    assert!(held(&actors.rule(&cycle(second), at(3))), "it waits for the refusal of another");
}

#[test]
fn an_agent_asks_no_sooner_after_it_came_back() {
    let actors = bench();
    let claude = Joining {
        name: "Claude",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let first = Connection(20);
    let id = actors.join_named(first, (&claude, Tile::here(1)), at(0)).expect("it joins");
    refused(&actors, first, 1);
    actors.leave(first);
    actors.join_named(first, (&claude, Tile::here(1)), at(2)).expect("it joins");
    assert!(!held(&actors.rule(&cycle(first), at(3))));
    actors.silence(Connection::LOCAL, id).expect("silenced");
    actors.leave(first);
    actors.join_named(first, (&claude, Tile::here(1)), at(20)).expect("it joins");
    assert!(!held(&actors.rule(&cycle(first), at(20))));
    assert_eq!(actors.silence(first, agent().id), Err(ActorsError::NotAPerson));
    assert_eq!(actors.silence(Connection::LOCAL, person().id), Err(ActorsError::IsAPerson));
}

#[test]
fn resume_on_a_script_lifts_the_wait_of_its_agent() {
    let actors = bench();
    let script = actors.join_script(SCRIPT, AGENT, ("one", Trust::Asks), at(1)).expect("it joins");
    refused(&actors, SCRIPT, 1);
    actors.resume(Connection::LOCAL, script).expect("the person lets it");
    assert!(held(&actors.rule(&cycle(SCRIPT), at(2))));
}

#[test]
fn the_persons_own_script_waits_for_no_refusal_but_can_be_silenced() {
    let actors = bench();
    let script = actors.join_script(SCRIPT, Connection::LOCAL, ("mine", Trust::Asks), at(1)).expect("it joins");
    refused(&actors, SCRIPT, 1);
    assert!(held(&actors.rule(&cycle(SCRIPT), at(2))), "the next run asks at once");
    actors.silence(Connection::LOCAL, script).expect("silenced");
    assert!(!held(&actors.rule(&cycle(SCRIPT), at(3))));
}

#[test]
fn resume_on_a_script_lets_its_agent_ask_again() {
    let actors = bench();
    let script = actors.join_script(SCRIPT, AGENT, ("one", Trust::Asks), at(1)).expect("it joins");
    actors.silence(Connection::LOCAL, script).expect("silenced");
    assert!(!held(&actors.rule(&cycle(AGENT), at(2))), "the silence holds for the agent");
    actors.resume(Connection::LOCAL, script).expect("the person lets it");
    assert!(held(&actors.rule(&cycle(AGENT), at(3))), "the agent asks again");
    assert!(held(&actors.rule(&cycle(SCRIPT), at(3))), "so does its script");
}

/// An agent in no tile that gives itself the name `name`.
fn loose(name: &str) -> Joining<'_> {
    Joining { name, kind: ActorKind::Agent, face: Face::Mcp, client: None }
}

#[test]
fn an_agent_in_no_tile_waits_for_a_refusal_under_another_name_too() {
    let actors = bench();
    refused(&actors, AGENT, 1);
    actors.leave(AGENT);
    let next = Connection(20);
    actors.join(next, &loose("other"), at(2)).expect("it joins");
    assert!(matches!(refusal(actors.rule(&cycle(next), at(3))), Refusal::RefusedBefore { .. }));
    assert!(held(&actors.rule(&cycle(next), at(11))), "the wait is over");
}

#[test]
fn an_agent_in_no_tile_arrives_silenced_and_stopped_as_the_one_before() {
    let actors = bench();
    actors.silence(Connection::LOCAL, agent().id).expect("silenced");
    actors.leave(AGENT);
    let (next, third, tile) = (Connection(20), Connection(21), Connection(22));
    let id = actors.join(next, &loose("other"), at(2)).expect("it joins");
    assert_eq!(refusal(actors.rule(&cycle(next), at(3))), Refusal::Silenced);
    actors.stop(Connection::LOCAL, Some(id)).expect("stopped");
    actors.leave(next);
    let id = actors.join(third, &loose("third"), at(4)).expect("it joins");
    assert_eq!(refusal(actors.rule(&cycle(third), at(5))), Refusal::Stopped);
    actors.join_named(tile, (&loose("Claude"), Tile::here(1)), at(5)).expect("it joins");
    assert!(held(&actors.rule(&cycle(tile), at(5))), "the agent of a tile is known to be another one");
    actors.resume(Connection::LOCAL, id).expect("the person lets it");
    assert!(held(&actors.rule(&cycle(third), at(6))), "it asks and acts again");
    actors.leave(third);
    actors.join(next, &loose("fourth"), at(7)).expect("it joins");
    assert!(held(&actors.rule(&cycle(next), at(20))), "so does the next one");
}

#[test]
fn a_stop_reaches_no_other_agent_that_is_here() {
    let actors = bench();
    let other = Connection(20);
    actors.join(other, &loose("other"), at(1)).expect("it joins");
    actors.stop(Connection::LOCAL, Some(agent().id)).expect("stopped");
    assert!(held(&actors.rule(&cycle(other), at(2))), "the person sees both, and stopped one");
}

#[test]
fn a_question_taken_back_is_put_once_in_ten_seconds() {
    let actors = bench();
    let put = |on, seconds| match actors.rule(&cycle(on), at(seconds)) {
        Ruling::Held { approval, .. } => Ok(approval),
        other => Err(refusal(other)),
    };
    actors.withdraw(put(AGENT, 1).expect("held"));
    assert!(matches!(put(AGENT, 2), Err(Refusal::TakenBack { .. })));
    let stood = put(AGENT, 11).expect("ten seconds after it was put");
    actors.withdraw(stood);
    let stood = put(AGENT, 30).expect("held");
    // a client that gave up after a minute may ask again at once
    actors.withdraw(stood);
    put(AGENT, 90).expect("held");
    actors.leave(AGENT);
    let next = Connection(20);
    actors.join(next, &loose("other"), at(91)).expect("it joins");
    assert!(
        matches!(put(next, 91), Err(Refusal::TakenBack { .. })),
        "a new connection makes it no other question"
    );
}

/// The agent's script, which asks as the agent does.
fn joins_script(actors: &Actors) -> sw_api_types::ActorId {
    actors.join_script(SCRIPT, AGENT, ("one", Trust::Asks), at(1)).expect("it joins")
}

#[test]
fn what_a_run_did_is_taken_back_where_no_question_may_be_put() {
    for silences in [false, true] {
        let actors = bench();
        let script = joins_script(&actors);
        if silences {
            actors.silence(Connection::LOCAL, script).expect("silenced");
        } else {
            let Ruling::Held { approval, .. } = actors.rule(&cycle(SCRIPT), at(1)) else {
                panic!("held")
            };
            actors.withdraw(approval);
        }
        assert!(!held(&actors.rule(&cycle(SCRIPT), at(2))), "it may not ask; silences: {silences}");
        actors.cleans_up(SCRIPT, Some(cycle(SCRIPT).path));
        let back = actors.rule(&cycle(SCRIPT), at(2));
        assert!(matches!(back, Ruling::Allow { .. }), "silences: {silences}: {back:?}");
        actors.cleans_up(SCRIPT, None);
        assert!(!matches!(actors.rule(&cycle(SCRIPT), at(2)), Ruling::Allow { .. }), "it was answered");
    }
}

#[test]
fn a_refusal_to_take_back_holds_until_the_run_is_stopped() {
    let actors = bench();
    let script = joins_script(&actors);
    let path = cycle(SCRIPT).path;
    actors.cleans_up(SCRIPT, Some(path));
    refused(&actors, SCRIPT, 1);
    let again = refusal(actors.rule(&cycle(SCRIPT), at(2)));
    assert!(matches!(again, Refusal::RefusedBefore { .. }), "the person said no: {again:?}");
    actors.silence(Connection::LOCAL, script).expect("silenced");
    for seconds in [3, 60] {
        assert_eq!(refusal(actors.rule(&cycle(SCRIPT), at(seconds))), Refusal::Silenced, "Silence makes it no yes");
    }
    actors.makes_safe(SCRIPT, path, true);
    assert!(
        matches!(actors.rule(&cycle(SCRIPT), at(61)), Ruling::Allow { .. }),
        "a declared safe value at the end"
    );
    actors.cleans_up(SCRIPT, Some(path));
    actors.stop(Connection::LOCAL, Some(agent().id)).expect("stopped");
    assert!(matches!(actors.rule(&cycle(SCRIPT), at(62)), Ruling::Allow { .. }), "the stopped run takes it back");
}
