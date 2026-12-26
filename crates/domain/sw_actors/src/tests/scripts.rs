//! What a script may do: the rights of whoever started it, never more.

use super::{AGENT, BENCH, agent, at, bench, cycle, device, refusal, role};
use crate::{Actors, Call, Connection, Device, JoinError, Joining, Reach, Refusal, Rights, Ruling, Settled, Tile, Trust};
use sw_actors_api::ActorsError;
use sw_api_types::{ActorKind, AnswerOwned, DeviceMatchOwned, Effects, Face, GrantEnd, GrantSpecOwned};
use ww_si::Seq;
use ww_si::units::Event;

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
    actors.grant(Connection::LOCAL, (spec, BENCH), at(3)).expect("granted");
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
fn a_call_past_its_own_project_asks_for_every_agent_and_script() {
    let actors = bench();
    script(&actors, Connection::LOCAL, Trust::Every);
    let edit = |connection, rights| Call {
        effects: Effects::EDIT,
        device: Device::App,
        rights,
        instructions: &[],
        ..cycle(connection)
    };
    for connection in [AGENT, SCRIPT] {
        assert!(allowed(&actors.rule(&edit(connection, Rights::Policy), at(2))), "the policy allows an edit");
        assert!(held(&actors.rule(&edit(connection, Rights::Asks), at(2))), "one that asks is held");
    }
    assert!(allowed(&actors.rule(&edit(Connection::LOCAL, Rights::Asks), at(2))), "a person is asked nothing");
    let spec = GrantSpecOwned {
        actor: agent().id,
        device: DeviceMatchOwned::App,
        effects: Effects::EDIT,
        ends: GrantEnd::SessionEnd,
    };
    actors.grant(Connection::LOCAL, (spec, BENCH), at(3)).expect("granted");
    assert!(held(&actors.rule(&edit(AGENT, Rights::Asks), at(4))), "a yes to its edits is none to this");
}

#[test]
fn the_next_agent_of_a_name_has_nothing_of_the_one_before() {
    let actors = bench();
    let joining = Joining {
        name: "Claude",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let own = Connection(20);
    let id = actors.join_named(own, (&joining, Tile::here(3)), at(1)).expect("it joins");
    let old = actors.join_script(SCRIPT, own, ("power", Trust::Every), at(1)).expect("the script joins");
    actors.leave(own);
    assert_eq!(actors.scripts_to_end(), [old]);
    let spec = GrantSpecOwned {
        actor: id,
        device: DeviceMatchOwned::App,
        effects: Effects::EDIT,
        ends: GrantEnd::SessionEnd,
    };
    actors.grant(Connection::LOCAL, (spec, BENCH), at(2)).expect("a departed one is still known");
    assert_eq!(actors.join_named(own, (&joining, Tile::here(4)), at(3)), Ok(id));
    assert!(actors.grants(at(3)).is_empty(), "granted to the one before");
    let edit = Call { effects: Effects::EDIT, device: Device::App, ..cycle(SCRIPT) };
    assert!(matches!(actors.rule(&edit, at(4)), Ruling::Refuse { .. }), "the script of the one before");
}

#[test]
fn an_agent_of_another_pc_and_its_script_stay_in_the_apps_folders() {
    let actors = bench();
    let anywhere = Reach { read_anywhere: true, write_anywhere: true };
    actors.set_reach(anywhere);
    let joining = Joining {
        name: "Claude@build",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let far = Connection(20);
    actors.join_named(far, (&joining, Tile::far(3)), at(1)).expect("it joins");
    actors.join_script(SCRIPT, far, ("power", Trust::Every), at(1)).expect("the script joins");
    assert_eq!([far, SCRIPT, AGENT].map(|on| actors.reach_of(on)), [Reach::NONE, Reach::NONE, anywhere]);
    actors.leave(far);
    assert_eq!(actors.reach_of(SCRIPT), Reach::NONE, "also once the agent left");
}

#[test]
fn an_agent_of_another_pc_stops_itself_and_its_scripts_alone() {
    let actors = bench();
    let joining = Joining {
        name: "Claude@build",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let far = Connection(20);
    let own = actors.join_named(far, (&joining, Tile::far(3)), at(1)).expect("it joins");
    let own_script = actors.join_script(SCRIPT, far, ("power", Trust::Every), at(1)).expect("the script joins");
    let spec = |actor| GrantSpecOwned {
        actor,
        device: DeviceMatchOwned::Any,
        effects: Effects::ACTUATE,
        ends: GrantEnd::SessionEnd,
    };
    let granted = |actor| actors.grant(Connection::LOCAL, (spec(actor), BENCH), at(2)).expect("granted");
    let (theirs, mine) = (granted(agent().id), granted(own_script));
    for caller in [far, SCRIPT] {
        let seen = actors.seen_by(caller);
        assert_eq!([own, own_script, agent().id].map(|id| seen.has(id)), [true, true, false], "{caller:?}");
        assert_eq!(actors.stop(caller, Some(agent().id)), Err(ActorsError::UnknownActor), "{caller:?}");
        assert_eq!(actors.revoke(caller, theirs), Err(ActorsError::UnknownGrant), "{caller:?}");
    }
    actors.revoke(far, mine).expect("its own script's");
    actors.stop(far, None).expect("its own");
    let is_stopped = |id| actors.get(id).expect("known").stopped;
    assert_eq!([own, own_script, agent().id].map(is_stopped), [true, true, false]);
    actors.revoke(AGENT, theirs).expect("an agent of this PC ends any");
    actors.stop(AGENT, Some(own)).expect("and stops any");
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

/// The role pw0 has the device of `key` at `revision`.
fn pw0_is(actors: &Actors, key: &str, revision: u64) {
    actors.roles_are(&[("pw0".to_owned(), Some(key.to_owned()))], Seq::<Event, u64>::new(revision));
}

/// The script's call on pw0 while it has the device of `key`.
fn on(key: &str) -> Call<'_> {
    Call { device: device("pw0", Some(key)), ..cycle(SCRIPT) }
}

/// Answers the script's held call on `key` with a grant until the session ends.
fn grant_the_script(actors: &Actors, key: &str) {
    let Ruling::Held { approval, .. } = actors.rule(&on(key), at(2)) else {
        panic!("held")
    };
    let answer = AnswerOwned::Grant { ends: GrantEnd::SessionEnd };
    actors.answer(Connection::LOCAL, approval, answer, at(3)).expect("answered");
}

#[test]
fn an_agents_grant_covers_its_script_no_wider_than_the_agent() {
    let actors = bench();
    pw0_is(&actors, "usb:a", 1);
    script(&actors, AGENT, Trust::Every);
    let spec = GrantSpecOwned {
        actor: agent().id,
        device: DeviceMatchOwned::Role(role("pw0")),
        effects: Effects::ACTUATE,
        ends: GrantEnd::Calls(2),
    };
    actors.grant(Connection::LOCAL, (spec, BENCH), at(1)).expect("granted");
    let wider = Call { effects: Effects::ACTUATE.union(Effects::RESET), ..on("usb:a") };
    assert!(held(&actors.rule(&wider, at(2))), "an effect the grant does not name");
    let elsewhere = Call { device: device("pw1", Some("usb:a")), ..on("usb:a") };
    assert!(held(&actors.rule(&elsewhere, at(2))), "a role the grant does not name");
    assert!(allowed(&actors.rule(&on("usb:a"), at(2))));
    assert!(allowed(&actors.rule(&Call { connection: AGENT, ..on("usb:a") }, at(2))));
    assert!(held(&actors.rule(&on("usb:a"), at(2))), "the agent and its script share the calls");
}

#[test]
fn what_an_agents_script_may_do_ends_when_the_role_gets_another_device() {
    let actors = bench();
    pw0_is(&actors, "usb:a", 1);
    script(&actors, AGENT, Trust::Every);
    grant_the_script(&actors, "usb:a");
    assert!(allowed(&actors.rule(&on("usb:a"), at(4))));
    pw0_is(&actors, "usb:b", 2);
    let Ruling::Held { mut waiter, .. } = actors.rule(&on("usb:b"), at(5)) else {
        panic!("another device asks")
    };
    pw0_is(&actors, "usb:c", 3);
    assert_eq!(waiter.try_recv().expect("sent"), Some(Settled::DeviceMoved));
}

#[test]
fn a_list_the_person_saw_is_for_the_device_the_role_had() {
    let actors = bench();
    pw0_is(&actors, "usb:a", 1);
    script(&actors, Connection::LOCAL, Trust::Listed(vec![cycle(SCRIPT).path.to_owned()]));
    pw0_is(&actors, "usb:a", 2);
    assert!(allowed(&actors.rule(&on("usb:a"), at(2))), "the same device");
    pw0_is(&actors, "usb:b", 3);
    assert!(held(&actors.rule(&on("usb:b"), at(2))), "the person saw the list for another device");
}

#[test]
fn a_scripts_own_grant_ends_when_its_agent_stops_or_leaves() {
    for leaves in [false, true] {
        let actors = bench();
        pw0_is(&actors, "usb:a", 1);
        script(&actors, AGENT, Trust::Every);
        grant_the_script(&actors, "usb:a");
        let reset = Call { effects: Effects::RESET, ..on("usb:a") };
        let Ruling::Held { mut waiter, .. } = actors.rule(&reset, at(4)) else {
            panic!("held")
        };
        if leaves {
            actors.leave(AGENT);
        } else {
            actors.stop(Connection::LOCAL, Some(agent().id)).expect("stopped");
        }
        assert!(actors.grants(at(5)).is_empty(), "leaves: {leaves}");
        assert_eq!(waiter.try_recv().expect("sent"), Some(Settled::Stopped), "leaves: {leaves}");
        assert_eq!(refusal(actors.rule(&on("usb:a"), at(5))), Refusal::Stopped, "leaves: {leaves}");
        let read = Call { effects: Effects::READ, ..on("usb:a") };
        assert!(allowed(&actors.rule(&read, at(5))), "it may read; leaves: {leaves}");
    }
}

#[test]
fn a_stopped_script_takes_back_what_it_did_and_no_more() {
    for leaves in [false, true] {
        let actors = bench();
        pw0_is(&actors, "usb:a", 1);
        script(&actors, AGENT, Trust::Every);
        actors.cleans_up(SCRIPT, Some(cycle(SCRIPT).path));
        assert!(held(&actors.rule(&on("usb:a"), at(2))), "while its agent is here it asks as before");
        if leaves {
            actors.leave(AGENT);
        } else {
            actors.stop(Connection::LOCAL, Some(agent().id)).expect("stopped");
        }
        assert!(allowed(&actors.rule(&on("usb:a"), at(3))), "the call the app names; leaves: {leaves}");
        let other = Call { path: "devices.pw0.plug.vbus_off", ..on("usb:a") };
        assert_eq!(refusal(actors.rule(&other, at(3))), Refusal::Stopped, "another one; leaves: {leaves}");
        let permanent = Call { effects: Effects::PERMANENT, ..on("usb:a") };
        assert!(!allowed(&actors.rule(&permanent, at(3))), "no script makes a permanent change; leaves: {leaves}");
        actors.cleans_up(SCRIPT, None);
        assert_eq!(refusal(actors.rule(&on("usb:a"), at(3))), Refusal::Stopped, "it was answered; leaves: {leaves}");
        actors.cleans_up(SCRIPT, Some(cycle(SCRIPT).path));
        pw0_is(&actors, "usb:b", 2);
        assert_eq!(refusal(actors.rule(&on("usb:b"), at(4))), Refusal::Stopped, "another device; leaves: {leaves}");
    }
}

#[test]
fn a_safe_value_that_takes_back_needs_no_question_and_another_no_more_than_the_rights() {
    let actors = bench();
    script(&actors, AGENT, Trust::Every);
    let path = cycle(SCRIPT).path;
    actors.makes_safe(SCRIPT, path, false);
    assert!(held(&actors.rule(&cycle(SCRIPT), at(2))), "another value asks as the agent does");
    actors.makes_safe(SCRIPT, path, true);
    assert!(allowed(&actors.rule(&cycle(SCRIPT), at(2))), "nobody would answer in time");
    let other = Call { path: "devices.pw0.plug.vbus_off", ..cycle(SCRIPT) };
    assert!(held(&actors.rule(&other, at(2))), "only the named call");
    actors.cleans_up(SCRIPT, None);
    assert!(held(&actors.rule(&cycle(SCRIPT), at(2))), "it was answered");
    actors.stop(Connection::LOCAL, Some(agent().id)).expect("stopped");
    actors.makes_safe(SCRIPT, path, false);
    assert_eq!(refusal(actors.rule(&cycle(SCRIPT), at(3))), Refusal::Stopped, "nobody allowed it");
    actors.makes_safe(SCRIPT, path, true);
    assert!(allowed(&actors.rule(&cycle(SCRIPT), at(3))));
}

#[test]
fn a_persons_safe_value_goes_out_after_a_stop() {
    let actors = bench();
    script(&actors, Connection::LOCAL, Trust::Every);
    actors.stop(Connection::LOCAL, None).expect("stopped");
    assert_eq!(refusal(actors.rule(&cycle(SCRIPT), at(2))), Refusal::Stopped);
    actors.makes_safe(SCRIPT, cycle(SCRIPT).path, false);
    assert!(allowed(&actors.rule(&cycle(SCRIPT), at(2))), "the person declared it before the stop");
}

#[test]
fn a_script_may_what_its_starter_may_and_nothing_permanent() {
    let actors = bench();
    for of in [Connection::LOCAL, AGENT] {
        assert!(actors.script_may(of, Device::App, Effects::ACTUATE), "asked first or not");
        assert!(!actors.script_may(of, Device::App, Effects::PERMANENT));
    }
    assert!(!actors.script_may(SCRIPT, Device::App, Effects::READ), "nobody is there");
}

#[test]
fn a_persons_script_that_is_stopped_takes_back_what_it_did_too() {
    let actors = bench();
    script(&actors, Connection::LOCAL, Trust::Listed(Vec::new()));
    assert!(actors.scripts_to_end().is_empty(), "it runs");
    actors.stop(Connection::LOCAL, None).expect("stopped");
    assert_eq!(actors.scripts_to_end().len(), 1, "the switch for all stops it");
    assert_eq!(refusal(actors.rule(&cycle(SCRIPT), at(2))), Refusal::Stopped);
    actors.cleans_up(SCRIPT, Some(cycle(SCRIPT).path));
    assert!(allowed(&actors.rule(&cycle(SCRIPT), at(2))), "without a question");
}

#[test]
fn a_script_that_starts_as_its_agent_is_stopped_is_to_end() {
    let actors = bench();
    actors.stop(Connection::LOCAL, Some(agent().id)).expect("stopped");
    script(&actors, AGENT, Trust::Every);
    assert_eq!(actors.scripts_to_end().len(), 1, "the stop came first, and holds for it too");
}

#[test]
fn an_agent_never_takes_back_as_a_script_does() {
    let actors = bench();
    actors.cleans_up(AGENT, Some(cycle(AGENT).path));
    actors.stop(Connection::LOCAL, Some(agent().id)).expect("stopped");
    assert_eq!(refusal(actors.rule(&cycle(AGENT), at(2))), Refusal::Stopped);
}

#[test]
fn an_ended_run_keeps_its_name() {
    let actors = bench();
    let id = actors
        .join_script(SCRIPT, Connection::LOCAL, ("power", Trust::Every), at(1))
        .expect("the script joins");
    let name = actors.get(id).expect("it is here").name.as_str().to_owned();
    actors.leave(SCRIPT);
    assert!(actors.list().iter().all(|actor| actor.id != id), "it is no more among those present");
    assert_eq!(actors.name_of(id), Some(name), "its acts still have a name");
    assert_eq!(actors.name_of(sw_api_types::ActorId(0)), None, "nobody has this id");
}

#[test]
fn an_agent_stops_its_own_work_and_its_scripts_alone() {
    let actors = bench();
    let person = actors.me(Connection::LOCAL).expect("it is here").id;
    script(&actors, AGENT, Trust::Every);
    let run = actors.me(SCRIPT).expect("it is here").id;
    let of_agent = |actors: &Actors| [agent().id, run, person].map(|actor| actors.may_stop_work(AGENT, actor));
    assert_eq!(of_agent(&actors), [true, true, false]);
    assert!(actors.may_stop_work(SCRIPT, agent().id), "a script works for its agent");
    assert!(!actors.may_stop_work(SCRIPT, person));
    assert!(
        [agent().id, run, person].into_iter().all(|actor| actors.may_stop_work(Connection::LOCAL, actor)),
        "a person any"
    );

    actors.leave(SCRIPT);
    assert_eq!(of_agent(&actors), [true, true, false], "what an ended run began is still its agent's");
    assert!(!actors.may_stop_work(SCRIPT, run), "nobody is there");

    script(&actors, Connection::LOCAL, Trust::Every);
    let persons = actors.me(SCRIPT).expect("it is here").id;
    assert!(!actors.may_stop_work(AGENT, persons), "a person's script is not the agent's");
    assert!(!actors.may_stop_work(SCRIPT, agent().id));
}

/// What a run began is its starter's, so nobody else gets its name: no later run, and no agent, which a tile names as given.
#[test]
fn the_name_of_an_ended_run_is_nobodys() {
    let actors = bench();
    script(&actors, Connection::LOCAL, Trust::Every);
    let ended = actors.me(SCRIPT).expect("it is here");
    actors.leave(SCRIPT);
    let joining = Joining {
        name: ended.name.as_str(),
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let of_tile = actors.join_named(Connection(50), (&joining, Tile::here(5)), at(2));
    assert_eq!(of_tile, Err(JoinError::NameInUse));

    script(&actors, AGENT, Trust::Every);
    assert_ne!(actors.me(SCRIPT).expect("it is here").id, ended.id, "a later run of the script has its own");
    assert!(!actors.may_stop_work(SCRIPT, ended.id));
}

#[test]
fn an_ended_run_has_no_rights_left() {
    let actors = bench();
    script(&actors, Connection::LOCAL, Trust::Every);
    actors.leave(SCRIPT);
    assert!(!allowed(&actors.rule(&cycle(SCRIPT), at(2))), "its name is kept, its trust is not");
}

#[test]
fn work_goes_on_until_its_actor_or_whoever_started_it_is_stopped_or_leaves() {
    let id = |actors: &Actors, connection| actors.me(connection).expect("it is here").id;
    let both = |actors: &Actors, script, agent| (actors.goes_on(script), actors.goes_on(agent));
    for leaves in [false, true] {
        let actors = bench();
        script(&actors, AGENT, Trust::Every);
        let (run, starter) = (id(&actors, SCRIPT), id(&actors, AGENT));
        assert_eq!(both(&actors, run, starter), (true, true));
        if leaves {
            actors.leave(AGENT);
        } else {
            actors.stop(Connection::LOCAL, Some(starter)).expect("stopped");
        }
        assert_eq!(both(&actors, run, starter), (false, false), "leaves: {leaves}");
    }
    let actors = bench();
    script(&actors, Connection::LOCAL, Trust::Every);
    let (run, person) = (id(&actors, SCRIPT), id(&actors, Connection::LOCAL));
    assert_eq!(both(&actors, run, person), (true, true));
    actors.leave(SCRIPT);
    assert_eq!(both(&actors, run, person), (false, true), "the run is over");
}
