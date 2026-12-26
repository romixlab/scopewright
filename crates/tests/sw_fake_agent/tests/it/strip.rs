//! The approval strip under the terminal (AI-29).

use crate::{Bench, until};
use egui::{Event, Key, Modifiers, PointerButton};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_actors::{Call, Connection, Device, Joining, Named, Nth, ProjectKey, Rights, Ruling, Settled, Tile, Waiter};
use sw_agent_ui::AgentWidget;
use sw_api::sw_api_types::ww_si::Bytes;
use sw_api::sw_api_types::{ActorKind, Effects, Face, SessionId};

const APPROVE: &str = "Approve once";
const REFUSE: &str = "Refuse";
const GRANT: &str = "Grant pw0 actuate for this session";

const ALWAYS: &str = "Always on this PC: pw0 actuate";

/// The frames of a quarter second each after which the buttons are awake.
const AWAKE_STEPS: usize = 3;

/// The frames after which the row under the terminal is gone.
const GONE_STEPS: usize = 6;

/// A tile with the fake agent running in it, and the calls its agent makes.
struct Asking {
    bench: Bench,
    h: Harness<'static, AgentWidget>,
    /// The name of the tile's agent.
    name: String,
    tile: Tile,
    /// The hub's key of the device under pw0.
    key: Option<&'static str>,
    /// The connection the next call comes on.
    next: u32,
}

impl Asking {
    fn new() -> Self {
        let bench = Bench::new();
        let mut h = bench.tile();
        crate::tile::start_fake(&mut h);
        let seat = bench.commands.agents().seats().first().expect("the program runs").clone();
        let (name, tile) = (seat.name, Tile::here(seat.tile.0).running("Claude"));
        Self { bench, h, name, tile, key: None, next: 900 }
    }

    /// The tile's agent calls `path` on pw0, which the policy asks the person about.
    fn asks(&mut self, path: &str) -> Waiter {
        self.asks_hiding(path, 0)
    }

    /// The same, with `hidden` bytes of its arguments not shown.
    fn asks_hiding(&mut self, path: &str, hidden: u32) -> Waiter {
        let connection = Connection(self.next);
        self.next += 1;
        let (actors, now) = (self.bench.commands.actors(), self.bench.commands.now());
        let joining = Joining {
            name: &self.name,
            kind: ActorKind::Agent,
            face: Face::Mcp,
            client: None,
        };
        actors.join_named(connection, (&joining, self.tile.clone()), now).expect("the tile's agent joins");
        let call = Call {
            connection,
            device: Device::Role { name: "pw0", key: self.key },
            path,
            args: &(r#"{"off_ms":250}"#, Bytes::new(hidden)),
            project: Some(Named {
                key: ProjectKey { session: SessionId(1), nth: Nth(0) },
                name: "bench",
            }),
            once: false,
            effects: Effects::ACTUATE,
            rights: Rights::Policy,
            instructions: &[],
            reads: None,
            says: "",
        };
        match actors.rule(&call, now) {
            Ruling::Held { waiter, .. } => waiter,
            other => panic!("the call waits for the person: {other:?}"),
        }
    }

    /// Presses and lets go of the mouse on `label` within one frame.
    fn click_at_once(&mut self, label: &str) {
        let pos = self.h.get_by_label(label).rect().center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.h.input_mut().events.extend([Event::PointerMoved(pos), button(true), button(false)]);
        self.h.step();
    }

    fn is_off(&self, label: &str) -> bool {
        self.h.get_by_label(label).accesskit_node().is_disabled()
    }

    /// The answer the call of `waiter` gets.
    fn answer(&mut self, waiter: &mut Waiter) -> Settled {
        until("an answer to the call", || {
            self.h.step();
            settled(waiter)
        })
    }
}

/// How the call of `waiter` was settled, once it was.
fn settled(waiter: &mut Waiter) -> Option<Settled> {
    waiter.try_recv().expect("the actors hold the call")
}

#[test]
fn no_strip_while_no_call_waits() {
    let bench = Bench::new();
    let h = bench.tile();
    assert!(h.query_by_label("waiting for you").is_none());
}

#[test]
fn a_waiting_call_is_shown_under_a_smaller_terminal() {
    let mut asking = Asking::new();
    let before = asking.h.get_by_label("Terminal").rect();
    let _call = asking.asks("devices.pw0.plug.vbus_cycle");
    asking.h.run_steps(2);
    let h = &asking.h;
    assert!(h.query_by_label("waiting for you").is_some());
    assert!(h.query_by_label_contains("asks to run plug vbus cycle").is_some(), "the command in words");
    assert!(h.query_by_label("on pw0").is_some(), "its device");
    assert!(h.query_by_label("in bench").is_some(), "its project");
    assert!(h.query_by_label("actuate").is_some(), "its effect");
    assert!(h.query_by_label(r#"{"off_ms":250}"#).is_some(), "its arguments");
    assert!(h.query_by_label_contains(" left").is_some(), "the time it has");
    let (terminal, refuse) = (h.get_by_label("Terminal").rect(), h.get_by_label(REFUSE).rect());
    assert!(terminal.bottom() <= refuse.top(), "the strip is under the terminal, not over it");
    assert_eq!(terminal.min, before.min, "its first row stays where it was");
    assert!(terminal.height() < before.height(), "the terminal has the smaller room");
}

/// The heights the terminal had, each new one noted, over `steps` frames.
fn heights(asking: &mut Asking, seen: &mut Vec<f32>, steps: usize) {
    for _ in 0..steps {
        asking.h.step();
        let height = asking.h.get_by_label("Terminal").rect().height();
        if seen.last() != Some(&height) {
            seen.push(height);
        }
    }
}

#[test]
fn calls_in_a_row_change_the_terminal_once_and_the_last_one_gives_its_room_back() {
    let mut asking = Asking::new();
    let mut seen = Vec::new();
    heights(&mut asking, &mut seen, 2);
    for _ in 0..3 {
        let mut call = asking.asks("devices.pw0.plug.vbus_cycle");
        heights(&mut asking, &mut seen, 1 + AWAKE_STEPS);
        asking.click_at_once(APPROVE);
        assert!(matches!(asking.answer(&mut call), Settled::Approved { grant: None, .. }));
        heights(&mut asking, &mut seen, 2);
    }
    assert_eq!(seen.len(), 2, "one new size for three calls: {seen:?}");
    heights(&mut asking, &mut seen, GONE_STEPS);
    assert_eq!(seen.len(), 3, "and one once they are over: {seen:?}");
    assert_eq!(seen.first(), seen.last(), "the size it had");
}

#[test]
fn a_click_at_once_does_nothing_and_one_after_half_a_second_approves() {
    let mut asking = Asking::new();
    let mut call = asking.asks("devices.pw0.plug.vbus_cycle");
    asking.h.step();
    assert!(asking.is_off(APPROVE), "asleep it looks off");
    asking.click_at_once(APPROVE);
    asking.h.run_steps(AWAKE_STEPS);
    assert_eq!(settled(&mut call), None, "the click came too early");

    assert!(!asking.is_off(APPROVE), "it is awake");
    asking.click_at_once(APPROVE);
    let answer = asking.answer(&mut call);
    assert!(matches!(answer, Settled::Approved { grant: None, .. }), "approved once: {answer:?}");
    asking.h.run_steps(2);
    assert!(asking.h.query_by_label("waiting for you").is_none(), "the strip went with its call");
}

#[test]
fn a_call_that_is_not_shown_whole_can_only_be_refused() {
    let mut asking = Asking::new();
    let mut call = asking.asks_hiding("devices.pw0.plug.vbus_cycle", 77);
    asking.h.run_steps(AWAKE_STEPS);
    assert!(asking.h.query_by_label_contains("77 bytes of this call").is_some());
    assert!(asking.is_off(APPROVE) && asking.is_off(GRANT) && !asking.is_off(REFUSE));
    asking.click_at_once(APPROVE);
    asking.h.run_steps(2);
    assert_eq!(settled(&mut call), None);
    asking.click_at_once(REFUSE);
    assert!(matches!(asking.answer(&mut call), Settled::Refused { .. }));
}

#[test]
fn a_press_that_began_while_the_buttons_slept_answers_nothing() {
    let mut asking = Asking::new();
    let mut call = asking.asks("devices.pw0.plug.vbus_cycle");
    asking.h.step();
    let pos = asking.h.get_by_label(APPROVE).rect().center();
    asking.h.hover_at(pos);
    asking.h.drag_at(pos);
    asking.h.step();
    asking.h.run_steps(AWAKE_STEPS);
    assert!(!asking.is_off(APPROVE), "it woke under the pressed button");
    asking.h.drop_at(pos);
    asking.h.run_steps(4);
    assert_eq!(settled(&mut call), None);
}

#[test]
fn a_grant_runs_the_next_call_unasked() {
    let mut asking = Asking::new();
    let mut call = asking.asks("devices.pw0.plug.vbus_cycle");
    asking.h.run_steps(1 + AWAKE_STEPS);
    asking.click_at_once("Grant pw0 actuate for this session");
    let answer = asking.answer(&mut call);
    assert!(matches!(answer, Settled::Approved { grant: Some(_), .. }), "approved with a grant: {answer:?}");
}

#[test]
fn enter_in_the_terminal_approves_nothing() {
    let mut asking = Asking::new();
    asking.h.get_by_label("Terminal").focus();
    asking.h.run_steps(2);
    let mut call = asking.asks("devices.pw0.plug.vbus_cycle");
    asking.h.run_steps(1 + AWAKE_STEPS);
    asking.h.key_press(Key::Enter);
    asking.h.key_press(Key::Space);
    asking.h.run_steps(4);
    assert_eq!(settled(&mut call), None);
    assert!(asking.h.get_by_label("Terminal").is_focused(), "the person goes on typing");
}

#[test]
fn no_key_reaches_the_buttons_from_outside_the_terminal() {
    let mut asking = Asking::new();
    let mut call = asking.asks("devices.pw0.plug.vbus_cycle");
    asking.h.run_steps(1 + AWAKE_STEPS);
    asking.h.ctx.memory_mut(|memory| {
        if let Some(id) = memory.focused() {
            memory.surrender_focus(id);
        }
    });
    for _ in 0..6 {
        asking.h.key_press(Key::Tab);
        asking.h.run_steps(2);
        for label in [APPROVE, REFUSE] {
            assert!(!asking.h.get_by_label(label).is_focused(), "Tab passes {label}");
        }
    }
    assert_eq!(settled(&mut call), None);
}

#[test]
fn a_click_on_the_strip_leaves_the_keyboard_with_the_terminal() {
    let mut asking = Asking::new();
    asking.h.get_by_label("Terminal").focus();
    asking.h.run_steps(2);
    let mut call = asking.asks("devices.pw0.plug.vbus_cycle");
    asking.h.run_steps(1 + AWAKE_STEPS);
    asking.click_at_once(REFUSE);
    let answer = asking.answer(&mut call);
    assert!(matches!(answer, Settled::Refused { .. }), "refused: {answer:?}");
    asking.h.run_steps(2);
    assert!(asking.h.get_by_label("Terminal").is_focused());
}

#[test]
fn a_second_call_folds_and_sleeps_when_it_takes_the_place_of_the_first() {
    let mut asking = Asking::new();
    let mut first = asking.asks("devices.pw0.plug.vbus_cycle");
    let mut second = asking.asks("devices.pw0.power.cut");
    asking.h.run_steps(1 + AWAKE_STEPS);
    assert!(asking.h.query_by_label_contains("run plug vbus cycle").is_some(), "the oldest shows");
    assert!(asking.h.query_by_label_contains("run power cut").is_none(), "the other is folded");
    asking.h.get_by_label("Behind it: 1 call").click();
    asking.h.run_steps(6);
    assert!(asking.h.query_by_label_contains("run power cut").is_some(), "the fold opens");

    asking.click_at_once(REFUSE);
    let answer = until("the first call's answer, and the second in its place", || {
        asking.h.step();
        settled(&mut first)
    });
    assert!(matches!(answer, Settled::Refused { .. }), "refused: {answer:?}");
    until("the second call alone", || {
        if asking.h.query_by_label_contains("run plug vbus cycle").is_none() {
            return Some(());
        }
        asking.h.step();
        None
    });
    assert!(asking.is_off(APPROVE), "the buttons sleep again");
    asking.click_at_once(APPROVE);
    assert_eq!(settled(&mut second), None, "a click meant for the first call answers nothing");
}

#[test]
fn always_is_kept_by_a_click_alone() {
    let mut asking = Asking::new();
    let folder = tempfile::tempdir().expect("a scratch folder");
    let zero = sw_api::sw_api_types::WallTime::new(sw_api::sw_api_types::ww_si::Nanos::new(0));
    asking.bench.commands.actors().keep_in(folder.path(), zero);
    asking.key = Some("usb:c0de:cafe:A1");
    let mut call = asking.asks("devices.pw0.plug.vbus_cycle");
    asking.h.run_steps(AWAKE_STEPS);
    assert!(!asking.is_off(ALWAYS));
    for _ in 0..8 {
        asking.h.key_press(Key::Tab);
        asking.h.key_press(Key::Enter);
        asking.h.step();
    }
    assert!(!folder.path().join("grants.json").exists(), "no key keeps it");
    if settled(&mut call).is_none() {
        asking.click_at_once(ALWAYS);
        assert!(matches!(asking.answer(&mut call), Settled::Approved { grant: Some(_), .. }));
        assert!(folder.path().join("grants.json").exists());
    } else {
        panic!("a key answered the call");
    }
}

#[test]
fn always_is_off_for_a_device_without_a_serial_number() {
    let mut asking = Asking::new();
    let folder = tempfile::tempdir().expect("a scratch folder");
    let zero = sw_api::sw_api_types::WallTime::new(sw_api::sw_api_types::ww_si::Nanos::new(0));
    asking.bench.commands.actors().keep_in(folder.path(), zero);
    asking.key = Some("usb:c0de:cafe@3-1");
    let _call = asking.asks("devices.pw0.plug.vbus_cycle");
    asking.h.run_steps(AWAKE_STEPS);
    assert!(asking.is_off(ALWAYS));
    assert!(!asking.is_off(APPROVE));
}
