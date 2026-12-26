//! The one stop button, and Stop and Resume per actor.

use crate::answers::until;
use crate::{Bench, poll};
use egui_kittest::kittest::Queryable;
use sw_actors::{Call, Connection, Device, Joining, Rights, Ruling, Tile};
use sw_api::sw_api_types::{ActorKind, AnswerOwned, Effects, Face, WallTime};
use ww_si::{Bytes, Nanos};

fn stopped(bench: &Bench) -> bool {
    bench.commands.actors().get(Bench::agent_id()).expect("the agent is connected").stopped
}

#[test]
fn stop_every_agent_withdraws_the_held_call_and_resume_lifts_it() {
    let bench = Bench::new();
    let mut call = bench.agent_cycles();
    let mut h = bench.harness();
    h.get_by_label("Stop every agent").click();
    h.run_steps(4);
    assert!(stopped(&bench), "the agent is stopped");
    assert!(poll(&mut call).expect("the held call ends").is_err(), "its held call is withdrawn");
    h.get_by_label("stopped");
    assert!(crate::disabled(&h, "Stop every agent"), "nothing left to stop");

    h.get_by_label("Resume").click();
    h.run_steps(4);
    assert!(!stopped(&bench), "the agent runs again");
    assert!(!crate::disabled(&h, "Stop every agent"), "it can be stopped again");
}

#[test]
fn stop_every_agent_waits_for_an_agent() {
    let bench = Bench::alone();
    let h = bench.harness();
    assert!(crate::disabled(&h, "Stop every agent"), "no agent is connected");
    h.get_by_label("roman");
}

#[test]
fn silence_refuses_what_waits_until_the_agent_may_ask_again() {
    let bench = Bench::new();
    let mut call = bench.agent_cycles();
    let mut h = bench.harness();
    h.get_by_label("Silence").click();
    h.run_steps(4);
    assert!(poll(&mut call).expect("the held call ends").is_err(), "it is refused");
    let silenced = || bench.commands.actors().get(Bench::agent_id()).expect("the agent is connected").silenced;
    assert!(silenced() && !stopped(&bench));
    h.get_by_label("silenced");
    h.get_by_label("Let it ask").click();
    h.run_steps(4);
    assert!(!silenced(), "it asks again");
    let _call = bench.agent_cycles();
}

#[test]
fn a_stop_says_that_what_is_kept_still_counts_for_the_next_agent() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let bench = Bench::alone();
    let actors = bench.commands.actors();
    actors.keep_in(folder.path(), WallTime::new(Nanos::new(0)));
    let joining = Joining {
        name: "Claude",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let (claude, now) = (Connection(40), bench.commands.now());
    actors.join_named(claude, (&joining, Tile::here(3).running("Claude")), now).expect("it joins");
    let call = Call {
        connection: claude,
        device: Device::App,
        path: "layouts.rename",
        args: &("", Bytes::new(0)),
        project: None,
        once: false,
        effects: Effects::PERSIST,
        rights: Rights::Policy,
        instructions: &[],
        reads: None,
        says: "",
    };
    let Ruling::Held { approval, .. } = actors.rule(&call, now) else {
        panic!("it asks")
    };
    let mut h = bench.harness();
    h.get_by_label("Stop every agent").click();
    h.run_steps(4);
    assert!(h.query_by_label_contains("still count").is_none(), "nothing is kept");
    h.get_by_label("Resume").click();
    h.run_steps(4);

    let Ruling::Held { approval: again, .. } = actors.rule(&call, now) else {
        panic!("it asks again")
    };
    assert_ne!(again, approval);
    actors.answer(Connection::LOCAL, again, AnswerOwned::Always, now).expect("kept");
    h.run_steps(2);
    h.get_by_label("Stop every agent").click();
    // the list is read on a thread of the disk
    until(&mut h, |h| {
        h.query_by_label_contains("1 answer still counts for the next agent. Settings, Agents").is_some()
    });
}
