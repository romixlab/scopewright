//! Whom the wait of a refused question and the silence reach.

use super::{AGENT, agent, at, bench, cycle, person};
use crate::{Actors, Connection, Joining, Ruling, Tile, Trust};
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
