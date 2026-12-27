//! A held call's card: Approve once, Grant for this session, Refuse with a reason.

use crate::{Bench, disabled, poll};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use std::cell::RefCell;
use sw_actors::{Connection, Device, Joining, Rights, Ruling, Settled, Tile};
use sw_actors_ui::AgentsPanel;
use sw_api::sw_api_types::{ActorKind, ApprovalStateOwned, Effects, Face, WallTime};
use ww_si::{Bytes, Nanos};

#[test]
fn a_held_call_shows_a_card() {
    let bench = Bench::new();
    let _call = bench.agent_cycles();
    let mut h = bench.harness();
    h.run_steps(2);
    h.get_by_label("Waiting for you (1)");
    h.get_by_label("devices.pw0.plug.vbus_cycle");
    h.get_by_label("Approve once");
    assert_eq!(h.state().waiting(), 1);
    h.snapshot_options("agents_waiting", &sw_ui_testkit::snapshot_options());
}

#[test]
fn approve_once_runs_the_held_call() {
    let bench = Bench::new();
    let mut call = bench.agent_cycles();
    let mut h = bench.harness();
    h.get_by_label("Approve once").click();
    h.run_steps(4);
    let reply = poll(&mut call).expect("the call ends once approved");
    assert!(reply.is_ok(), "the cycle runs: {reply:?}");
    assert_eq!(bench.device.cycles().len(), 1, "the device cycled once");
    assert_eq!(h.state().waiting(), 0);
    h.get_by_label("Waiting for you (0)");
    h.get_by_label("1 answered calls");
    assert!(bench.grants().is_empty(), "approving once grants nothing");
}

#[test]
fn a_grant_for_the_session_shows_under_grants_until_revoked() {
    let bench = Bench::new();
    let mut call = bench.agent_cycles();
    let mut h = bench.harness();
    h.get_by_label("Grant pw0 actuate for this session").click();
    h.run_steps(4);
    assert!(poll(&mut call).expect("the call ends once granted").is_ok(), "the cycle runs");
    let grants = bench.grants();
    let [grant] = grants.as_slice() else {
        panic!("one grant: {grants:?}")
    };
    assert_eq!(grant.spec.actor, Bench::agent_id());
    h.get_by_label("Grants (1)");

    h.get_by_label("Revoke").click();
    h.run_steps(4);
    assert!(bench.grants().is_empty(), "the grant ends");
    h.get_by_label("Grants (0)");
}

#[test]
fn refuse_sends_the_reason_typed() {
    let bench = Bench::new();
    let mut call = bench.agent_cycles();
    let mut h = bench.harness();
    h.get_by_role(egui::accesskit::Role::TextInput).focus();
    h.run_steps(1);
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("not on the bench");
    h.run_steps(1);
    h.get_by_label("Refuse").click();
    h.run_steps(4);
    assert!(poll(&mut call).expect("the call ends once refused").is_err(), "the agent's call is refused");
    let approvals = bench.approvals();
    let [approval] = approvals.as_slice() else {
        panic!("one approval: {approvals:?}")
    };
    let ApprovalStateOwned::Refused { why, .. } = &approval.state else {
        panic!("refused: {approval:?}")
    };
    assert_eq!(why.as_str(), "not on the bench");
    assert_eq!(bench.device.cycles().len(), 0, "the device never cycled");
}

#[test]
fn hovering_an_actor_outlines_its_places_once_in_the_accent() {
    let bench = Bench::new();
    let _call = bench.agent_cycles();
    let mut h = bench.harness();
    h.run_steps(2);
    h.get_all_by_label("claude-code#1").next().expect("the agent's name on its card").hover();
    h.run_steps(2);
    h.snapshot_options("agents_actor_hovered", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_yes_that_cannot_be_kept_shows_its_button_off() {
    let bench = Bench::new();
    let _call = bench.agent_cycles();
    let mut h = bench.harness();
    h.run_steps(2);
    assert!(disabled(&h, "Always on this PC: pw0 actuate"), "the agent is in no tile");
    assert!(!disabled(&h, "Approve once"));
}

#[test]
fn a_question_about_a_file_names_it_and_keeps_the_reading_of_files() {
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
    let tile = Tile::far(3, "ann@build").running("Claude");
    actors.join_named(Connection(5), (&joining, tile), bench.commands.now()).expect("it joins");
    let call = sw_actors::Call {
        connection: Connection(5),
        device: Device::App,
        path: "data.preview_import",
        args: &("", Bytes::new(0)),
        project: None,
        once: false,
        effects: Effects::READ,
        rights: Rights::Policy,
        instructions: &[],
        reads: Some(std::path::Path::new("/lab/notes.csv")),
        says: "",
    };
    let Ruling::Held { waiter, .. } = actors.rule(&call, bench.commands.now()) else {
        panic!("it asks")
    };
    let mut h = bench.harness();
    h.run_steps(2);
    h.get_by_label_contains("Reads /lab/notes.csv of this PC for an agent on ann@build");
    h.snapshot_options("agents_reads_file", &sw_ui_testkit::snapshot_options());
    h.get_by_label("Always on this PC: read files").click();
    // the call is let go once the answer is on the disk
    let waiter = RefCell::new(waiter);
    until(&mut h, |_| match waiter.borrow_mut().try_recv() {
        Ok(Some(settled)) => {
            assert!(matches!(settled, sw_actors::Settled::Approved { .. }), "the call runs");
            true
        }
        Ok(None) => false,
        Err(gone) => panic!("the call ends without an answer: {gone}"),
    });
    let kept = actors.kept_grants(Connection::LOCAL).expect("the person reads them");
    assert!(kept.grants.iter().any(|grant| grant.files), "{kept:?}");
}

#[test]
fn a_yes_for_always_is_kept_by_a_click_alone() {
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
    let tile = Tile::far(3, "ann@build").running("Claude");
    actors.join_named(Connection(5), (&joining, tile), bench.commands.now()).expect("it joins");
    let call = sw_actors::Call {
        connection: Connection(5),
        device: Device::Role { name: "pw0", key: Some("usb:c0de:cafe:A1") },
        path: "devices.pw0.plug.vbus_cycle",
        args: &("", Bytes::new(0)),
        project: None,
        once: false,
        effects: Effects::ACTUATE,
        rights: Rights::Policy,
        instructions: &[],
        reads: None,
        says: "",
    };
    let Ruling::Held { mut waiter, .. } = actors.rule(&call, bench.commands.now()) else {
        panic!("it asks")
    };
    let mut h = bench.harness();
    h.run_steps(2);
    h.get_by_label("runs on ann@build");
    let mut seen = Vec::new();
    for _ in 0..12 {
        h.key_press(egui::Key::Tab);
        h.run_steps(1);
        seen.push(h.get_by_label("Always on this PC: pw0 actuate").accesskit_node().is_focused());
    }
    assert!(!seen.contains(&true), "Tab never reaches it");
    assert!(waiter.try_recv().expect("open").is_none());
    h.get_by_label("Always on this PC: pw0 actuate").click();
    until(&mut h, |_| folder.path().join("grants.json").exists());
    until(&mut h, |h| h.state().waiting() == 0);
    assert!(matches!(waiter.try_recv(), Ok(Some(Settled::Approved { grant: Some(_), .. }))));
}

/// Frames until `is_so`: the file is written on another thread.
pub(crate) fn until(h: &mut Harness<'_, AgentsPanel>, is_so: impl Fn(&Harness<'_, AgentsPanel>) -> bool) {
    let start = std::time::Instant::now();
    while !is_so(h) {
        assert!(start.elapsed() < std::time::Duration::from_secs(60), "never");
        std::thread::yield_now();
        h.run_steps(1);
    }
}

#[test]
fn no_answer_is_cut_off_at_the_edge() {
    let bench = Bench::new();
    let _call = bench.agent_cycles();
    let mut h = bench.harness();
    for width in [760.0, 700.0, 600.0, 460.0] {
        h.set_size(egui::vec2(width, 900.0));
        h.run_steps(3);
        for label in ["Approve once", "Always on this PC: pw0 actuate", "Refuse", "Silence"] {
            let right = h.get_by_label(label).rect().right();
            assert!(right <= width, "{label} ends at {right} of {width}");
        }
    }
}
