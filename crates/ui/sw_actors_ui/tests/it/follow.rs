//! The panel follows the session's changes: what another caller does shows in the next frames, what runs out goes
//! by itself, and an idle panel asks for no frame.

use crate::{AGENT, Bench};
use egui::ViewportId;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::sync::atomic::Ordering;
use std::time::Duration;
use sw_actors::{Connection, Joining};
use sw_actors_ui::AgentsPanel;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{ActorKind, DeviceMatchOwned, Effects, Face, GrantEnd, GrantSpecOwned, SessionTime};
use sw_api::sw_session_api::{History as _, Session as _};
use sw_commands::{CHANGE_READERS_MAX, PERSON_READERS_MAX};
use wire_weaver::{CallContext, ConnectionId};
use ww_si::Nanos;

/// Steps of the window that make a second.
const STEPS_PER_S: usize = 4;

/// Grants the agent to actuate until `ends`, as the person does elsewhere.
fn grant(bench: &Bench, ends: GrantEnd) {
    let spec = GrantSpecOwned {
        actor: Bench::agent_id(),
        device: DeviceMatchOwned::Any,
        effects: Effects::ACTUATE,
        ends,
    };
    let actors = bench.commands.actors();
    let key = sw_actors::ProjectKey { session: bench.commands.focused(), nth: sw_actors::Nth(0) };
    let project = sw_actors::Named { key, name: "bench" };
    actors.grant(Connection::LOCAL, (spec, project), bench.commands.now()).expect("the person grants");
}

/// The frame that hears of a change and reads, and the one that draws what was read.
fn next_frames(h: &mut Harness<'_, AgentsPanel>) {
    h.run_steps(2);
}

/// How long the window sleeps when nothing happens.
fn next_frame(h: &Harness<'_, AgentsPanel>) -> Option<Duration> {
    h.output().viewport_output.get(&ViewportId::ROOT).map(|v| v.repaint_delay)
}

#[test]
fn what_others_change_shows_in_the_next_frames() {
    let bench = Bench::alone();
    let mut h = bench.harness();
    assert!(h.query_by_label_contains("claude-code#1").is_none());

    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    bench.commands.actors().join(AGENT, &joining, bench.commands.now()).expect("the agent joins");
    next_frames(&mut h);
    assert!(h.query_all_by_label_contains("claude-code#1").next().is_some(), "the agent joined");

    let _call = bench.agent_cycles();
    next_frames(&mut h);
    assert_eq!(h.state().waiting(), 1, "its call waits");

    grant(&bench, GrantEnd::SessionEnd);
    next_frames(&mut h);
    h.get_by_label("Grants (1)");

    bench.commands.actors().leave(AGENT);
    next_frames(&mut h);
    h.get_by_label("Grants (0)");
    assert_eq!(h.state().waiting(), 0, "its call is withdrawn");
}

#[test]
fn a_timed_grant_goes_at_its_end() {
    let bench = Bench::new();
    let mut h = bench.harness();
    grant(&bench, GrantEnd::At(SessionTime::new(Nanos::new(3_000_000_000))));
    next_frames(&mut h);
    h.get_by_label("Grants (1)");

    // No change tells of the end: the panel reads then by itself, and draws the answer in the frame after.
    bench.clock.nanos.store(3_000_000_000, Ordering::SeqCst);
    h.run_steps(3 * STEPS_PER_S + 1);
    h.get_by_label("Grants (0)");
}

/// Opens `count` readers of the changes as the caller of `cx`, who keeps them open.
fn readers(bench: &Bench, cx: &CallContext, count: usize) -> Vec<impl Sized + use<>> {
    let session = bench.served.session();
    let open = || futures_lite::future::block_on(session.history().changes(cx, None));
    (0..count).map(|_| open().expect("served").expect("from now on")).collect()
}

#[test]
fn a_panel_without_the_changes_reads_each_second_and_follows_them_again() {
    let bench = Bench::new();
    let others = readers(&bench, &CallContext::local(), PERSON_READERS_MAX);
    let one_more = futures_lite::future::block_on(bench.served.session().history().changes(&CallContext::local(), None));
    assert!(one_more.is_err(), "the other readers leave the panel no place");
    let mut h = bench.harness();

    grant(&bench, GrantEnd::SessionEnd);
    h.run_steps(STEPS_PER_S + 1);
    h.get_by_label("Grants (1)");

    drop(others);
    h.run_steps(2 * STEPS_PER_S);
    bench.commands.actors().revoke(Connection::LOCAL, bench.grants()[0].id).expect("the person's own");
    next_frames(&mut h);
    h.get_by_label("Grants (0)");
}

#[test]
fn the_readers_of_an_agent_leave_a_panel_its_changes() {
    let bench = Bench::new();
    let mut h = bench.harness();
    let agent = CallContext::local().with_connection(ConnectionId(AGENT.0));
    let others = readers(&bench, &agent, 2 * CHANGE_READERS_MAX);
    next_frames(&mut h);

    grant(&bench, GrantEnd::SessionEnd);
    next_frames(&mut h);
    h.get_by_label("Grants (1)");
    drop(others);
}

#[test]
fn only_a_countdown_asks_for_frames() {
    let bench = Bench::new();
    let mut h = bench.harness();
    // egui's grid takes some frames to find its widths.
    h.run_steps(3 * STEPS_PER_S);
    assert_eq!(next_frame(&h), Some(Duration::MAX), "no timer runs");

    grant(&bench, GrantEnd::At(SessionTime::new(Nanos::new(60_000_000_000))));
    h.run_steps(3 * STEPS_PER_S);
    let next = next_frame(&h).expect("the window's output");
    assert!(next > Duration::ZERO && next <= Duration::from_secs(1), "the time left counts down: {next:?}");
}
