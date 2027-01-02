//! A call that asks the person each time, whoever makes it (DATA-26).

use super::{AGENT, BENCH, agent, at, bench, cuts, held, refusal};
use crate::{Actors, Call, Connection, Refusal, Rights, Ruling};
use sw_actors_api::{ActorsError, ApprovalFilter};
use sw_api_types::{AnswerOwned, DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned};

/// The connection on which the person's window shows the questions of its own calls.
const ASKING: Connection = Connection(40);

/// A call that calls a module which sends something out.
fn sends(connection: Connection) -> Call<'static> {
    Call {
        connection,
        path: "data.call_module",
        effects: Effects::OUTBOUND,
        rights: Rights::AsksAnyone,
        ..cuts()
    }
}

/// The bench whose person shows no question about an edit or about what leaves this PC.
fn asking() -> Actors {
    let actors = bench();
    let unasked = Effects::EDIT.union(Effects::OUTBOUND);
    actors.also_asking_on(Connection::LOCAL, ASKING, unasked).expect("the window joins");
    actors
}

#[test]
fn a_person_is_asked_each_time_whatever_they_leave_out() {
    let actors = asking();
    let id = held(&actors.rule(&sends(ASKING), at(1)));
    let grant = AnswerOwned::Grant { ends: GrantEnd::SessionEnd };
    assert_eq!(actors.answer(Connection::LOCAL, id, grant, at(1)), Err(ActorsError::AsksEachTime));
    actors.answer(Connection::LOCAL, id, AnswerOwned::Once, at(1)).expect("it still waits");
    held(&actors.rule(&sends(ASKING), at(2)));
    let edit = Call { rights: Rights::Policy, effects: Effects::EDIT, ..sends(ASKING) };
    assert!(matches!(actors.rule(&edit, at(3)), Ruling::Allow { .. }), "another call asks as before");
}

/// A call that cuts the recording of another project, such as a disconnect of its device (DEV-27).
#[test]
fn a_panel_that_shows_its_questions_asks_a_person_what_asks_each_time() {
    let cutting = |connection| Call { connection, path: "hub.disconnect", ..cuts() };
    let actors = bench();
    actors.also_asking_on(Connection::LOCAL, ASKING, Effects::NONE).expect("a panel joins");
    for second in [1, 2] {
        let id = held(&actors.rule(&cutting(ASKING), at(second)));
        actors.answer(Connection::LOCAL, id, AnswerOwned::Once, at(second)).expect("it waits");
    }
    let unasked = Call { rights: Rights::Policy, ..cutting(ASKING) };
    assert!(matches!(actors.rule(&unasked, at(3)), Ruling::Allow { .. }), "the policy lets a person do it");
    assert!(
        matches!(actors.rule(&cutting(Connection::LOCAL), at(4)), Ruling::Allow { .. }),
        "no question would show there"
    );
}

#[test]
fn a_persons_call_whose_question_shows_nowhere_is_refused() {
    let why = refusal(asking().rule(&sends(Connection::LOCAL), at(1)));
    assert!(matches!(why, Refusal::Unshown), "{why:?}");
}

#[test]
fn an_agent_with_a_grant_for_everything_is_asked_about_each_time() {
    let actors = asking();
    let every = Effects::NAMED.iter().fold(Effects::NONE, |all, (effect, _)| all.union(*effect));
    let spec = GrantSpecOwned {
        actor: agent().id,
        device: DeviceMatchOwned::App,
        effects: every,
        ends: GrantEnd::SessionEnd,
    };
    actors.grant(Connection::LOCAL, (spec, BENCH), at(0)).expect("granted");
    for second in [1, 2] {
        let id = held(&actors.rule(&sends(AGENT), at(second)));
        actors.answer(Connection::LOCAL, id, AnswerOwned::Once, at(second)).expect("answered");
    }
    let waiting = actors.approvals(ApprovalFilter { actor: None, pending: true }, at(3));
    assert!(waiting.is_empty(), "each was answered");
}

#[test]
fn every_refusal_that_says_the_same_each_time_has_its_words() {
    for why in [
        Refusal::NeedsPerson,
        Refusal::Stopped,
        Refusal::Silenced,
        Refusal::Unshown,
        Refusal::Clock,
    ] {
        assert!(!why.to_string().is_empty(), "{why:?}");
    }
}
