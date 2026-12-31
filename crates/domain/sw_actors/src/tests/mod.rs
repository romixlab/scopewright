//! The actors as the gate and the commands use them, and the helpers the module tests share.

mod scripts;

use crate::{
    Actors, Call, Connection, Device, Joining, Moved, Named, Nth, ProjectKey, Refusal, Rights, Ruling, Settings, Settled, Tile,
    WATCHERS_MAX, WatchersFull, Watching, actor_id,
};
use sw_actors_api::{ActorsError, ApprovalFilter};
use sw_api_types::{
    ActorInfoOwned, ActorKind, AnswerOwned, ApprovalId, ApprovalStateOwned, Authority, DeviceMatchOwned, Effects, Face, GrantEnd,
    GrantSpecOwned, RoleOwned, SessionId, SessionTime,
};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Nanos};

mod anyone;
mod data;
mod kept;
mod places;
mod waits;

/// The session time `seconds` after its zero.
pub(crate) fn at(seconds: i64) -> SessionTime {
    SessionTime::new(Nanos::new(seconds * 1_000_000_000))
}

pub(crate) fn role(name: &str) -> RoleOwned {
    RoleOwned(MaxLen::new(name.to_owned()).expect("a short role"))
}

/// The device of `key` under the role `name`.
pub(crate) fn device<'a>(name: &'a str, key: Option<&'a str>) -> Device<'a> {
    Device::Role { name, key }
}

fn info(name: &str, kind: ActorKind, face: Face) -> ActorInfoOwned {
    ActorInfoOwned {
        id: actor_id(name),
        name: MaxLen::new(name.to_owned()).expect("short"),
        kind,
        face,
        client: None,
        since: at(0),
        stopped: false,
        silenced: false,
    }
}

pub(crate) fn person() -> ActorInfoOwned {
    info("roman", ActorKind::Person, Face::Ui)
}

pub(crate) fn agent() -> ActorInfoOwned {
    info("claude-code#1", ActorKind::Agent, Face::Mcp)
}

/// The project the calls and the grants of these tests are for.
pub(crate) const BENCH: Named<'static> = Named {
    key: ProjectKey { session: SessionId(1), nth: Nth(0) },
    name: "bench",
};

const AGENT: Connection = Connection(17);

/// The person at the app and agent `claude-code#1` on connection 17; an approval waits 300 s.
fn bench() -> Actors {
    let actors = Actors::new("roman", Settings::default(), at(0)).expect("the person joins");
    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    actors.join(AGENT, &joining, at(0)).expect("the agent joins");
    actors
}

/// The arguments of [cycle].
const ARGS: (&str, Bytes<u32>) = ("off_ms: 500", Bytes::new(0));

fn cycle(connection: Connection) -> Call<'static> {
    Call {
        connection,
        device: device("pw0", None),
        path: "devices.pw0.plug.vbus_cycle",
        args: &ARGS,
        project: Some(BENCH),
        once: false,
        effects: Effects::ACTUATE,
        rights: Rights::Policy,
        instructions: &[],
        reads: None,
        says: "",
    }
}

fn refusal(ruling: Ruling) -> Refusal {
    match ruling {
        Ruling::Refuse { why, .. } => why,
        other => panic!("refused, got {other:?}"),
    }
}

#[test]
fn an_agents_actuate_waits_for_the_persons_approval() {
    let actors = bench();
    let Ruling::Held { actor, approval, expires, mut waiter } = actors.rule(&cycle(AGENT), at(1)) else {
        panic!("held for a person");
    };
    assert_eq!((actor, expires), (agent().id, at(301)));
    let pending = actors.approvals(ApprovalFilter { actor: None, pending: true }, at(2));
    assert_eq!(pending.first().map(|a| (a.id, a.args.as_str())), Some((approval, "off_ms: 500")));
    let refused = actors.answer(AGENT, approval, AnswerOwned::Once, at(2));
    assert_eq!(refused, Err(ActorsError::NotAPerson), "an agent cannot answer its own call");
    actors.answer(Connection::LOCAL, approval, AnswerOwned::Once, at(3)).expect("answered");
    assert_eq!(waiter.try_recv().expect("sent"), Some(Settled::Approved { by: person().id, grant: None }));
}

#[test]
fn a_grant_from_an_answer_lets_the_next_calls_through() {
    let actors = bench();
    let Ruling::Held { approval, .. } = actors.rule(&cycle(AGENT), at(1)) else {
        panic!("held")
    };
    let answer = AnswerOwned::Grant { ends: GrantEnd::Calls(1) };
    actors.answer(Connection::LOCAL, approval, answer, at(2)).expect("answered");
    let Ruling::Allow { via: Authority::Grant(_), .. } = actors.rule(&cycle(AGENT), at(3)) else {
        panic!("the grant covers the next call");
    };
    assert!(matches!(actors.rule(&cycle(AGENT), at(4)), Ruling::Held { .. }), "one call only");
}

#[test]
fn the_agent_of_another_tile_takes_a_name_without_what_the_last_one_was_granted() {
    let actors = bench();
    let claude = Joining {
        name: "Claude",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let (ended, new) = (Connection(20), Connection(21));
    actors.join_named(ended, (&claude, Tile::here(1)), at(0)).expect("it joins");
    let Ruling::Held { approval, .. } = actors.rule(&cycle(ended), at(1)) else {
        panic!("held")
    };
    let answer = AnswerOwned::Grant { ends: GrantEnd::Calls(5) };
    actors.answer(Connection::LOCAL, approval, answer, at(2)).expect("answered");

    // the program of tile 1 ended, and its connection is still to leave
    actors.join_named(new, (&claude, Tile::here(2)), at(3)).expect("the name is free");
    assert!(actors.me(ended).is_err(), "the ended one left");
    assert!(matches!(actors.rule(&cycle(new), at(4)), Ruling::Held { .. }), "the grant was not for this one");
    actors.leave(ended);
    assert!(actors.me(new).is_ok(), "the late leave of the ended one takes nothing from it");
}

#[test]
fn a_refusal_names_the_person_and_why() {
    let actors = bench();
    let Ruling::Held { approval, mut waiter, .. } = actors.rule(&cycle(AGENT), at(1)) else {
        panic!("held")
    };
    let why = MaxLen::new("not now".to_owned()).expect("short");
    actors.answer(Connection::LOCAL, approval, AnswerOwned::Refuse { why }, at(2)).expect("answered");
    let settled = waiter.try_recv().expect("sent");
    let expected = Settled::Refused {
        by: person().id,
        name: "roman".to_owned(),
        why: "not now".to_owned(),
    };
    assert_eq!(settled, Some(expected));
}

#[test]
fn an_answer_after_the_wait_is_too_late() {
    let actors = bench();
    let Ruling::Held { approval, mut waiter, .. } = actors.rule(&cycle(AGENT), at(1)) else {
        panic!("held")
    };
    let late = actors.answer(Connection::LOCAL, approval, AnswerOwned::Once, at(301));
    assert_eq!(late, Err(ActorsError::NotPending));
    assert_eq!(waiter.try_recv().expect("sent"), Some(Settled::Expired));
}

#[test]
fn a_stopped_agent_may_only_read() {
    let actors = bench();
    let Ruling::Held { mut waiter, approval, .. } = actors.rule(&cycle(AGENT), at(1)) else {
        panic!("held")
    };
    actors.stop(AGENT, None).expect("anyone may stop");
    assert_eq!(waiter.try_recv().expect("sent"), Some(Settled::Stopped));
    let listed = actors.approvals(ApprovalFilter { actor: None, pending: false }, at(2));
    assert!(matches!(listed.first().map(|a| (a.id, &a.state)), Some((id, ApprovalStateOwned::Refused { .. })) if id == approval));
    assert_eq!(refusal(actors.rule(&cycle(AGENT), at(2))), Refusal::Stopped);
    let read = Call { effects: Effects::READ, ..cycle(AGENT) };
    assert!(matches!(actors.rule(&read, at(2)), Ruling::Allow { .. }));
    assert_eq!(actors.resume(AGENT, agent().id), Err(ActorsError::NotAPerson));
    assert_eq!(actors.stop(AGENT, Some(person().id)), Err(ActorsError::IsAPerson));
    actors.resume(Connection::LOCAL, agent().id).expect("resumed");
    assert!(matches!(actors.rule(&cycle(AGENT), at(3)), Ruling::Held { .. }));
}

#[test]
fn hard_rules_come_before_the_policy() {
    let actors = bench();
    let set_policy = Call {
        effects: Effects::PERSIST,
        rights: Rights::Gives,
        instructions: &[],
        reads: None,
        says: "",
        device: Device::App,
        ..cycle(AGENT)
    };
    assert_eq!(refusal(actors.rule(&set_policy, at(1))), Refusal::NeedsPerson);
    let unbound = refusal(actors.rule(&cycle(Connection(99)), at(1)));
    assert_eq!(unbound, Refusal::NoActor { connection: Connection(99) });
    assert_eq!(unbound.to_string(), "no actor on connection 99");
    let unknown_effect = Call { effects: Effects::NONE, ..cycle(AGENT) };
    assert!(matches!(actors.rule(&unknown_effect, at(1)), Ruling::Held { .. }), "counted as destructive: asked");
    let permanent = Call { effects: Effects::PERMANENT, ..cycle(AGENT) };
    assert!(matches!(refusal(actors.rule(&permanent, at(1))), Refusal::Policy { .. }));
    assert!(matches!(
        actors.rule(&cycle(Connection::LOCAL), at(1)),
        Ruling::Allow { via: Authority::Policy, .. }
    ));
}

#[test]
fn leaving_withdraws_the_open_approvals() {
    let actors = bench();
    let Ruling::Held { mut waiter, .. } = actors.rule(&cycle(AGENT), at(1)) else {
        panic!("held")
    };
    actors.leave(AGENT);
    assert_eq!(waiter.try_recv().expect("sent"), Some(Settled::Stopped));
    assert!(actors.me(AGENT).is_err());
    assert_eq!(actors.get(agent().id).map(|a| a.name), Some(agent().name), "still known for its acts");
}

/// A policy that refuses everything still lets the person edit it and answer, and anyone stop or revoke: the
/// `actors` commands never pass the policy.
#[test]
fn no_policy_locks_the_person_out_of_the_actors_commands() {
    let actors = bench();
    let nothing = sw_api_types::PolicyOwned { rules: MaxLen::new(Vec::new()).expect("empty") };
    actors.set_policy(Connection::LOCAL, nothing).expect("the person sets it");
    let app = |connection, effects, rights| Call { device: Device::App, effects, rights, ..cycle(connection) };
    for (effects, rights) in [
        (Effects::PERSIST, Rights::Gives),
        (Effects::EDIT, Rights::Gives),
        (Effects::EDIT, Rights::TakesAway),
    ] {
        let ruling = actors.rule(&app(Connection::LOCAL, effects, rights), at(1));
        assert!(matches!(ruling, Ruling::Allow { .. }), "{rights:?} runs for the person: {ruling:?}");
    }
    assert!(matches!(
        refusal(actors.rule(&app(Connection::LOCAL, Effects::EDIT, Rights::Policy), at(1))),
        Refusal::Policy { .. }
    ));
    actors.stop(Connection::LOCAL, Some(agent().id)).expect("stopped");
    let stop = actors.rule(&app(AGENT, Effects::EDIT, Rights::TakesAway), at(2));
    assert!(matches!(stop, Ruling::Allow { .. }), "a stopped agent may still stop: {stop:?}");
    assert_eq!(refusal(actors.rule(&app(AGENT, Effects::EDIT, Rights::Gives), at(2))), Refusal::NeedsPerson);
}

/// Counts its wakes.
struct Wakes(std::sync::atomic::AtomicUsize);

impl std::task::Wake for Wakes {
    fn wake(self: std::sync::Arc<Self>) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[test]
fn a_call_that_starts_or_stops_waiting_moves_the_generation_and_wakes() {
    let actors = bench();
    let wakes = std::sync::Arc::new(Wakes(std::sync::atomic::AtomicUsize::new(0)));
    let _watching = actors.wake_on_waiting(std::task::Waker::from(wakes.clone())).expect("room");
    let woken = || wakes.0.load(std::sync::atomic::Ordering::SeqCst);
    let start = actors.waiting_generation();

    let read = Call { effects: Effects::READ, ..cycle(AGENT) };
    assert!(matches!(actors.rule(&read, at(1)), Ruling::Allow { .. }), "the policy allows a read");
    assert_eq!((actors.waiting_generation(), woken()), (start, 0), "an allowed call waits for nobody");

    let Ruling::Held { approval, .. } = actors.rule(&cycle(AGENT), at(1)) else {
        panic!("held for a person")
    };
    assert_ne!(actors.waiting_generation(), start, "a call started waiting");
    assert_eq!(woken(), 1);

    let held = actors.waiting_generation();
    actors.answer(Connection::LOCAL, approval, AnswerOwned::Once, at(2)).expect("the person answers");
    assert_ne!(actors.waiting_generation(), held, "the call stopped waiting");
    assert_eq!(woken(), 2);
}

#[test]
fn twenty_tiles_are_all_woken_until_they_close() {
    let actors = bench();
    let mut tiles: Vec<_> = (0..20)
        .map(|_| {
            let wakes = std::sync::Arc::new(Wakes(std::sync::atomic::AtomicUsize::new(0)));
            let watching = actors.wake_on_waiting(std::task::Waker::from(wakes.clone())).expect("room");
            (wakes, Some(watching))
        })
        .collect();
    let woken = |tiles: &[(std::sync::Arc<Wakes>, Option<Watching>)]| -> Vec<usize> {
        tiles.iter().map(|(wakes, _)| wakes.0.load(std::sync::atomic::Ordering::SeqCst)).collect()
    };

    let Ruling::Held { approval, .. } = actors.rule(&cycle(AGENT), at(1)) else {
        panic!("held for a person")
    };
    assert_eq!(woken(&tiles), [1; 20], "the call wakes every tile");

    tiles.iter_mut().take(10).for_each(|(_, watching)| *watching = None);
    actors.answer(Connection::LOCAL, approval, AnswerOwned::Once, at(2)).expect("the person answers");
    let (closed, open) = (woken(&tiles[..10]), woken(&tiles[10..]));
    assert_eq!((closed, open), (vec![1; 10], vec![2; 10]), "a closed tile is woken no more");
}

#[test]
fn a_closed_watcher_makes_room_when_all_places_are_taken() {
    let actors = bench();
    let mut watching: Vec<_> = (0..WATCHERS_MAX)
        .map(|_| actors.wake_on_waiting(std::task::Waker::noop().clone()).expect("room"))
        .collect();
    assert_eq!(actors.wake_on_waiting(std::task::Waker::noop().clone()).err(), Some(WatchersFull));
    drop(watching.pop());
    assert!(actors.wake_on_waiting(std::task::Waker::noop().clone()).is_ok());
}

#[test]
fn a_follower_hears_what_moved_and_nothing_else() {
    let actors = std::sync::Arc::new(bench());
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (told, asked) = (heard.clone(), actors.clone());
    actors.follow(std::sync::Arc::new(move |moved| {
        asked.list();
        told.lock().expect("not poisoned").push(moved);
    }));
    let heard = || std::mem::take(&mut *heard.lock().expect("not poisoned"));

    let Ruling::Held { approval, .. } = actors.rule(&cycle(AGENT), at(1)) else {
        panic!("held for a person")
    };
    assert_eq!(heard(), [Moved::Approval(approval)], "asked");
    let grant = AnswerOwned::Grant { ends: GrantEnd::Calls(1) };
    actors.answer(Connection::LOCAL, approval, grant, at(2)).expect("the person answers");
    assert_eq!(heard(), [Moved::Grants, Moved::Approval(approval)], "answered with a grant");
    assert!(matches!(actors.rule(&cycle(AGENT), at(3)), Ruling::Allow { .. }), "the grant covers it");
    assert_eq!(heard(), [Moved::Grants], "its one call is used");

    let policy = actors.policy();
    actors.set_policy(Connection::LOCAL, policy).expect("the person sets it");
    actors.resume(Connection::LOCAL, agent().id).expect("the person resumes it");
    actors.grants(at(4));
    assert_eq!(heard(), [], "the same policy, an actor that was not stopped, a read");

    actors.stop(Connection::LOCAL, None).expect("stopped");
    assert_eq!(heard(), [Moved::Actors]);
    actors.leave(AGENT);
    assert_eq!(heard(), [Moved::Actors]);
}

/// The approval the call waits for.
fn held(ruling: &Ruling) -> ApprovalId {
    match ruling {
        Ruling::Held { approval, .. } => *approval,
        other => panic!("held, got {other:?}"),
    }
}

/// A call that ends a recording of others, whatever the policy allows.
fn cuts() -> Call<'static> {
    Call {
        device: Device::App,
        path: "session.project.close",
        effects: Effects::EDIT,
        rights: Rights::Asks,
        instructions: &[],
        reads: None,
        says: "",
        ..cycle(AGENT)
    }
}

#[test]
fn no_grant_covers_a_call_that_asks_each_time() {
    let actors = bench();
    let spec = GrantSpecOwned {
        actor: agent().id,
        device: DeviceMatchOwned::App,
        effects: Effects::EDIT,
        ends: GrantEnd::SessionEnd,
    };
    actors.grant(Connection::LOCAL, (spec, BENCH), at(0)).expect("granted");
    let id = held(&actors.rule(&cuts(), at(1)));
    let shown = actors.approvals(ApprovalFilter { actor: None, pending: true }, at(1));
    assert_eq!(shown.first().map(|a| a.grants), Some(None), "the question says so");
    let grant = AnswerOwned::Grant { ends: GrantEnd::SessionEnd };
    assert_eq!(actors.answer(Connection::LOCAL, id, grant, at(1)), Err(ActorsError::AsksEachTime));
    actors.answer(Connection::LOCAL, id, AnswerOwned::Once, at(1)).expect("it still waits");
    held(&actors.rule(&cuts(), at(2)));
    let edit = Call { rights: Rights::Policy, ..cuts() };
    assert!(matches!(actors.rule(&edit, at(2)), Ruling::Allow { .. }), "an ordinary edit goes on");
    let files = ["/notes/CLAUDE.md".to_owned()];
    held(&actors.rule(&Call { instructions: &files, ..edit }, at(2)));
    let shown = actors.approvals(ApprovalFilter { actor: None, pending: true }, at(2));
    let shown = shown.first().expect("it asks");
    assert_eq!(shown.instructions.iter().map(|file| file.0.as_str()).collect::<Vec<_>>(), files);
    assert_eq!((shown.grants, shown.args_hidden), (None, Bytes::new(0)));
}

#[test]
fn a_refused_question_waits_before_it_is_put_again() {
    let actors = bench();
    let no = || AnswerOwned::Refuse { why: MaxLen::default() };
    let id = held(&actors.rule(&cycle(AGENT), at(1)));
    actors.answer(Connection::LOCAL, id, no(), at(2)).expect("answered");
    let Refusal::RefusedBefore { wait } = refusal(actors.rule(&cycle(AGENT), at(3))) else {
        panic!("it waits")
    };
    assert_eq!(wait, at(9).coord);
    let id = held(&actors.rule(&cycle(AGENT), at(12)));
    actors.answer(Connection::LOCAL, id, no(), at(12)).expect("answered");
    assert!(matches!(refusal(actors.rule(&cycle(AGENT), at(31))), Refusal::RefusedBefore { .. }), "longer");
    held(&actors.rule(&cycle(AGENT), at(32)));
}

#[test]
fn a_silenced_agent_asks_nothing_until_resumed() {
    let actors = bench();
    held(&actors.rule(&cycle(AGENT), at(1)));
    assert_eq!(actors.silence(AGENT, agent().id), Err(ActorsError::NotAPerson));
    assert_eq!(actors.silence(Connection::LOCAL, person().id), Err(ActorsError::IsAPerson));
    actors.silence(Connection::LOCAL, agent().id).expect("silenced");
    let waiting = actors.approvals(ApprovalFilter { actor: None, pending: true }, at(2));
    assert_eq!(waiting, vec![], "its question went");
    assert_eq!(refusal(actors.rule(&cycle(AGENT), at(2))), Refusal::Silenced);
    let edit = Call { effects: Effects::EDIT, ..cycle(AGENT) };
    assert!(matches!(actors.rule(&edit, at(2)), Ruling::Allow { .. }), "what the policy allows runs");
    actors.resume(Connection::LOCAL, agent().id).expect("resumed");
    held(&actors.rule(&cycle(AGENT), at(3)));
}
