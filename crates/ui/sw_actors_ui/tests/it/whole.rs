//! A held call is shown whole before it can be approved, with the project and the device it is for.

use crate::{AGENT, Bench, disabled};
use egui_kittest::kittest::Queryable;
use sw_actors::{Call, Device, Named, Nth, ProjectKey, Rights, Ruling, Waiter};
use sw_api::sw_api_types::{Effects, SessionId};
use ww_si::Bytes;

const GRANT: &str = "Grant pw0 actuate for this session";

/// The agent's call with `args`, of which `hidden` bytes are not shown, held for an answer.
fn held(bench: &Bench, args: &str, hidden: u32) -> Waiter {
    asked(bench, (args, hidden), Rights::Policy)
}

/// [held], with the right `rights`.
fn asked(bench: &Bench, shown: (&str, u32), rights: Rights) -> Waiter {
    asked_with(bench, shown, (rights, &[]))
}

/// [asked], for a call that writes the files `instructions` that agents follow.
fn asked_with(bench: &Bench, shown: (&str, u32), rights: (Rights, &[String])) -> Waiter {
    asked_as(bench, shown, rights, "")
}

/// [asked_with], for a call that `says` what it asks.
fn asked_as(bench: &Bench, (args, hidden): (&str, u32), (rights, instructions): (Rights, &[String]), says: &str) -> Waiter {
    let call = Call {
        connection: AGENT,
        device: Device::Role { name: "pw0", key: None },
        path: "devices.pw0.plug.vbus_cycle",
        args: &(args, Bytes::new(hidden)),
        project: Some(Named {
            key: ProjectKey { session: SessionId(1), nth: Nth(0) },
            name: "bench\u{202e}",
        }),
        once: false,
        effects: Effects::ACTUATE,
        rights,
        instructions,
        reads: None,
        says,
    };
    match bench.commands.actors().rule(&call, bench.commands.now()) {
        Ruling::Held { waiter, .. } => waiter,
        other => panic!("the call waits for the person: {other:?}"),
    }
}

/// Arguments of many lines that end in `tail`.
fn long(tail: &str) -> String {
    format!("{{\"script\":\"{}{tail}\"}}", "harmless; ".repeat(2_000))
}

#[test]
fn a_file_agents_follow_is_shown_with_its_whole_path_and_why() {
    let bench = Bench::new();
    let folder = "a long folder name/".repeat(8);
    let _call = asked_with(&bench, ("{}", 0), (Rights::Policy, &[format!("/{folder}CLAUDE.md")]));
    let h = bench.harness();
    h.get_by_label_contains(&format!("/{folder}CLAUDE.md: an agent started in this folder will follow this file"));
    assert!(disabled(&h, "Grant for this session"), "it asks each time");
}

#[test]
fn what_a_call_asks_is_said_above_what_it_sends() {
    let bench = Bench::new();
    let _call = asked_as(&bench, ("{\"paths\":[]}", 0), (Rights::Asks, &[]), "wants to remove bench\u{202e}: 3 entries");
    let h = bench.harness();
    let says = h.get_by_label(r"It wants to remove bench\u{202e}: 3 entries").rect();
    let sends = h.get_by_label("{\"paths\":[]}").rect();
    assert!(says.bottom() <= sends.top(), "{says:?} is above {sends:?}");
}

#[test]
fn a_long_call_can_be_read_to_its_end_before_it_is_approved() {
    let bench = Bench::new();
    let _call = held(&bench, &long("THE-END"), 0);
    let mut h = bench.harness();
    h.get_by_label_contains(&format!("{} bytes in all", long("THE-END").len()));
    assert!(h.query_by_label_contains("THE-END").is_none(), "the rest is folded");
    h.get_by_label_contains("bytes in all").click();
    h.run_steps(30);
    let line = h.get_all_by_label_contains("harmless").nth(6).expect("a line under the fold").rect();
    h.hover_at(line.center());
    let down = egui::vec2(0.0, -10_000.0);
    h.step();
    h.event(egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Point,
        delta: down,
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(120);
    let end = h.get_by_label_contains("THE-END").rect();
    assert!(end.right() <= 760.0, "no line runs out of the window: {end:?}");
    assert!(!disabled(&h, "Approve once"), "all of it can be read");
}

#[test]
fn a_call_that_is_not_shown_whole_can_only_be_refused() {
    let bench = Bench::new();
    let mut call = held(&bench, "{}", 77);
    let mut h = bench.harness();
    h.get_by_label_contains("77 bytes of this call");
    assert!(disabled(&h, "Approve once") && disabled(&h, GRANT));
    assert!(!disabled(&h, "Refuse"));
    h.get_by_label("Approve once").click();
    h.run_steps(4);
    assert_eq!(call.try_recv(), Ok(None), "a click on it answers nothing");
    h.get_by_label("Refuse").click();
    h.run_steps(4);
    assert!(matches!(call.try_recv(), Ok(Some(sw_actors::Settled::Refused { .. }))));
}

#[test]
fn a_call_that_asks_each_time_offers_no_grant() {
    let bench = Bench::new();
    let mut call = asked(&bench, ("{}", 0), Rights::Asks);
    let mut h = bench.harness();
    assert!(disabled(&h, "Grant for this session") && !disabled(&h, "Approve once"));
    h.get_by_label("Approve once").click();
    h.run_steps(4);
    assert!(matches!(call.try_recv(), Ok(Some(sw_actors::Settled::Approved { grant: None, .. }))));
}

#[test]
fn a_card_names_the_project_and_the_device_and_hides_no_character() {
    let bench = Bench::new();
    let _call = held(&bench, "{\"a\":\"x\u{202e}y\"}", 0);
    let h = bench.harness();
    h.get_by_label(r"in bench\u{202e}");
    h.get_by_label("on pw0");
    h.get_by_label(r#"{"a":"x\u{202e}y"}"#);
}
