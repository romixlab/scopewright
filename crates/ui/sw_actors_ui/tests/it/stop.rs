//! The one stop button, and Stop and Resume per actor.

use crate::{Bench, poll};
use egui_kittest::kittest::Queryable;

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
