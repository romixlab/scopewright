//! What a person allowed stays with the device, the project and the call they saw.

use super::{AGENT, BENCH, agent, at, bench, cycle, device, role};
use crate::{Actors, Bound, Call, Connection, Named, Nth, ProjectKey, Ruling, Settled, Waiter};
use sw_actors_api::{ActorsError, ApprovalFilter};
use sw_api_types::{
    APPROVAL_ARGS_MAX, ARGS_TEXT_MAX, ActorMatch, AnswerOwned, ApprovalId, ApprovalOwned, ApprovalStateOwned, Authority, Decision,
    DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned, PolicyOwned, RuleOwned, SessionId,
};
use ww_api::prelude::MaxLen;
use ww_si::units::Event;
use ww_si::{Bytes, Seq};

const A: Option<&str> = Some("usb:a");
const B: Option<&str> = Some("usb:b");

/// The roles are `roles` at `revision`.
fn roles_are(actors: &Actors, roles: &[(&str, Option<&str>)], revision: u64) {
    let bound: Vec<Bound> = roles.iter().map(|(role, key)| ((*role).to_owned(), key.map(str::to_owned))).collect();
    actors.roles_are(&bound, Seq::<Event, u64>::new(revision));
}

/// The agent's call on pw0 while it has the device of `key`.
fn on(key: Option<&str>) -> Call<'_> {
    Call { device: device("pw0", key), ..cycle(AGENT) }
}

fn held(actors: &Actors, call: &Call<'_>) -> (ApprovalId, Waiter) {
    match actors.rule(call, at(1)) {
        Ruling::Held { approval, waiter, .. } => (approval, waiter),
        other => panic!("held for a person: {other:?}"),
    }
}

/// Grants the agent actuate on pw0 until the session ends.
fn grant(actors: &Actors) {
    let spec = GrantSpecOwned {
        actor: agent().id,
        device: DeviceMatchOwned::Role(role("pw0")),
        effects: Effects::ACTUATE,
        ends: GrantEnd::SessionEnd,
    };
    actors.grant(Connection::LOCAL, (spec, BENCH), at(0)).expect("granted");
}

fn shown(actors: &Actors, id: ApprovalId) -> ApprovalOwned {
    let all = actors.approvals(ApprovalFilter { actor: None, pending: false }, at(1));
    all.into_iter().find(|approval| approval.id == id).expect("listed")
}

#[test]
fn a_grant_ends_when_its_role_gets_another_device() {
    let actors = bench();
    roles_are(&actors, &[("pw0", A), ("pw1", B)], 1);
    grant(&actors);
    assert!(matches!(actors.rule(&on(A), at(1)), Ruling::Allow { via: Authority::Grant(_), .. }));

    roles_are(&actors, &[("pw0", None), ("pw1", B)], 2);
    assert_eq!(actors.grants(at(1)).len(), 1, "unplugged");
    roles_are(&actors, &[("pw0", A), ("pw1", B)], 3);
    assert!(matches!(actors.rule(&on(A), at(1)), Ruling::Allow { .. }), "the same device is back");

    roles_are(&actors, &[("pw0", B)], 4);
    assert!(actors.grants(at(1)).is_empty(), "another device");
    drop(held(&actors, &on(B)));
}

#[test]
fn a_grant_ends_when_its_role_is_taken_away() {
    let actors = bench();
    roles_are(&actors, &[("pw0", A)], 1);
    grant(&actors);
    roles_are(&actors, &[], 2);
    assert!(actors.grants(at(1)).is_empty());
}

#[test]
fn an_older_reading_of_the_roles_changes_nothing() {
    let actors = bench();
    roles_are(&actors, &[("pw0", A)], 5);
    grant(&actors);
    roles_are(&actors, &[("pw0", B)], 4);
    assert_eq!(actors.grants(at(1)).len(), 1);
    assert_eq!(actors.device_of("pw0").as_deref(), A);
}

#[test]
fn a_waiting_call_is_withdrawn_when_its_role_gets_another_device() {
    let actors = bench();
    roles_are(&actors, &[("pw0", A), ("pw1", B)], 1);
    let (id, mut waiter) = held(&actors, &on(A));
    let device = shown(&actors, id).device.expect("the approval names its device");
    assert_eq!(Some(device.0.as_str()), A);
    let (other, mut stays) = held(&actors, &Call { device: super::device("pw1", B), ..cycle(AGENT) });
    roles_are(&actors, &[("pw0", None), ("pw1", B)], 2);
    assert_eq!(waiter.try_recv().expect("open"), None, "unplugged");
    roles_are(&actors, &[("pw0", Some("usb:c")), ("pw1", B)], 3);
    assert_eq!(waiter.try_recv().expect("sent"), Some(Settled::DeviceMoved));
    assert_eq!(actors.answer(Connection::LOCAL, id, AnswerOwned::Once, at(1)), Err(ActorsError::NotPending));
    assert_eq!(stays.try_recv().expect("open"), None, "a call on another role waits on");
    assert_eq!(shown(&actors, other).state, ApprovalStateOwned::Pending);
}

#[test]
fn a_grant_made_with_an_answer_is_for_the_device_of_the_call() {
    let actors = bench();
    roles_are(&actors, &[("pw0", A)], 1);
    let (id, _waiter) = held(&actors, &on(A));
    let answer = AnswerOwned::Grant { ends: GrantEnd::SessionEnd };
    actors.answer(Connection::LOCAL, id, answer, at(1)).expect("answered");
    assert!(matches!(actors.rule(&on(A), at(1)), Ruling::Allow { .. }));
    drop(held(&actors, &on(B)));
}

#[test]
fn an_allow_of_a_role_turns_to_ask_when_the_role_gets_another_device() {
    let actors = bench();
    roles_are(&actors, &[("pw0", A)], 1);
    let rule = RuleOwned {
        actor: ActorMatch::Any,
        device: DeviceMatchOwned::Role(role("pw0")),
        effects: Effects::ACTUATE,
        decision: Decision::Allow,
    };
    let policy = PolicyOwned { rules: MaxLen::new(vec![rule]).expect("one rule") };
    actors.set_policy(Connection::LOCAL, policy).expect("set");
    assert!(matches!(actors.rule(&on(A), at(1)), Ruling::Allow { .. }));
    roles_are(&actors, &[("pw0", B)], 2);
    let decision = actors.policy().rules.first().map(|rule| rule.decision);
    assert_eq!(decision, Some(Decision::Ask));
    drop(held(&actors, &on(B)));
}

#[test]
fn a_waiting_call_names_its_project_and_is_withdrawn_by_its_close() {
    let actors = bench();
    let (id, mut waiter) = held(&actors, &on(None));
    let approval = shown(&actors, id);
    assert_eq!((approval.session, approval.project.as_str()), (Some(SessionId(1)), "bench"));
    actors.project_closed(ProjectKey { nth: Nth(1), ..BENCH.key });
    assert_eq!(waiter.try_recv().expect("open"), None, "the next project of its session is another");
    actors.project_closed(BENCH.key);
    assert_eq!(waiter.try_recv().expect("sent"), Some(Settled::ProjectClosed));
    assert_eq!(actors.answer(Connection::LOCAL, id, AnswerOwned::Once, at(1)), Err(ActorsError::NotPending));
}

#[test]
fn a_question_for_no_project_outlives_all_of_them() {
    let actors = bench();
    let (id, mut waiter) = held(&actors, &Call { project: None, once: true, ..on(None) });
    let approval = shown(&actors, id);
    assert_eq!((approval.session, approval.once), (None, true));
    actors.project_closed(BENCH.key);
    assert_eq!(waiter.try_recv().expect("open"), None);
}

#[test]
fn a_closed_project_takes_its_grants_along() {
    let actors = bench();
    grant(&actors);
    assert!(matches!(actors.rule(&on(None), at(1)), Ruling::Allow { via: Authority::Grant(_), .. }));
    let next = Named { key: ProjectKey { nth: Nth(1), ..BENCH.key }, name: "bench" };
    drop(held(&actors, &Call { project: Some(next), ..on(None) }));
    actors.project_closed(BENCH.key);
    assert!(actors.grants(at(1)).is_empty());
}

#[test]
fn a_call_not_shown_whole_can_only_be_refused() {
    let actors = bench();
    let long = "x".repeat(APPROVAL_ARGS_MAX + 5);
    for (args, hidden) in [(long.as_str(), 5), ("(not readable)", 9)] {
        let given = if hidden == 9 { 9 } else { 0 };
        let call = Call { args: &(args, Bytes::new(given)), ..on(None) };
        let (id, mut waiter) = held(&actors, &call);
        assert_eq!(shown(&actors, id).args_hidden, Bytes::new(hidden));
        let grant = AnswerOwned::Grant { ends: GrantEnd::SessionEnd };
        for yes in [AnswerOwned::Once, grant] {
            assert_eq!(actors.answer(Connection::LOCAL, id, yes, at(1)), Err(ActorsError::NotWhole));
        }
        assert!(actors.grants(at(1)).is_empty());
        assert_eq!(waiter.try_recv().expect("open"), None, "it still waits");
        let why = MaxLen::new("too long".to_owned()).expect("short");
        actors.answer(Connection::LOCAL, id, AnswerOwned::Refuse { why }, at(1)).expect("refused");
        actors.resume(Connection::LOCAL, agent().id).expect("it may ask again at once");
    }
}

#[test]
fn long_arguments_are_shown_whole_while_the_call_waits() {
    let actors = bench();
    let long = "x".repeat(ARGS_TEXT_MAX * 4);
    let (id, _waiter) = held(&actors, &Call { args: &(long.as_str(), Bytes::new(0)), ..on(None) });
    assert_eq!(shown(&actors, id).args.as_str(), long);
    actors.answer(Connection::LOCAL, id, AnswerOwned::Once, at(1)).expect("approved");
    let kept = shown(&actors, id);
    assert_eq!(kept.args.as_str().len(), ARGS_TEXT_MAX, "a settled one keeps its start");
    assert_eq!(kept.args_hidden, Bytes::new(3 * 1024));
}
