//! A lane or a stretch handed to the agent of a tile (AI-29).

use crate::{Bench, Fake, until};
use core::cell::Cell;
use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use sw_actors::{Call, Connection, Device, Joining, Named, Nth, ProjectKey, Rights, Ruling, Tile, Waiter};
use sw_agent::{Preset, Seat, TellError, TileId, Token};
use sw_agent_ui::AgentWidget;
use sw_api::sw_api_types::ww_si::{Bytes, Nanos};
use sw_api::sw_api_types::{ActorKind, Effects, Face, SessionId, SessionTime, TargetOwned, TimeRange, TrackId};
use sw_commands::{HandOver, HandOverError};
use sw_panels::carry::{self, Carried, Load};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ve_widget::Widget as _;

/// The span from 12.4 to 13.1 ms.
fn span() -> TimeRange {
    let at = |micros: i64| SessionTime::new(Nanos::new(micros * 1_000));
    TimeRange::new(at(12_400), at(13_100)).expect("start before end")
}

/// What the timeline hands over of the span on a lane called `lane`, of a track no run holds.
fn stretch(bench: &Bench, lane: &str) -> HandOver {
    let handed = bench.commands.handed(&[TrackId(1)], |_| lane.to_owned(), Some(span()));
    handed.expect("a span is always something")
}

/// [stretch] as the timeline carries it.
fn load(bench: &Bench, lane: &str) -> Load {
    Load { what: Ok(stretch(bench, lane)), aside: None }
}

/// Waits until `line` stands on the prompt of `fake`, and fails when it was sent for the person.
fn on_prompt(fake: &Fake, line: &str) {
    until(line, || fake.running.text().contains(line).then_some(()));
    assert!(!fake.running.text().contains("got "), "nothing was sent for the person");
}

fn ready(fake: &Fake) {
    until("the agent's prompt", || fake.running.text().contains("ready").then_some(()));
}

#[test]
fn a_span_reaches_the_prompt_without_enter() {
    let bench = Bench::new();
    let fake = bench.agent("Claude");
    ready(&fake);
    let what = stretch(&bench, "I2C1");
    assert_eq!(what.target, TargetOwned::Range(span()));
    bench.commands.hand_over(fake.tile, what).expect("it takes a line");
    on_prompt(&fake, "[sw:1 I2C1, 12.4 to 13.1 ms]");
}

#[test]
fn control_characters_in_a_lanes_name_do_not_reach_the_prompt() {
    let bench = Bench::new();
    let fake = bench.agent("Claude");
    ready(&fake);
    let what = stretch(&bench, "I2C\x1b[2J1\r\n\x07");
    bench.commands.hand_over(fake.tile, what).expect("it takes a line");
    on_prompt(&fake, "[sw:1 I2C[2J1, 12.4 to 13.1 ms]");
    assert!(fake.running.text().contains("ready"), "the screen was not cleared");
}

#[test]
fn an_ended_agent_says_why_it_takes_nothing() {
    let bench = Bench::new();
    let fake = bench.agent("Claude");
    ready(&fake);
    fake.running.pty.send(b"quit 0\r").expect("it runs");
    until("its end", || fake.running.end_of());
    let refused = until("the refusal", || bench.commands.hand_over(fake.tile, stretch(&bench, "I2C1")).err());
    assert_eq!(refused, HandOverError::Tell(TellError::Ended));
    assert_eq!(refused.to_string(), "the agent has ended");
}

#[test]
fn a_shell_is_offered_nothing_and_takes_nothing() {
    let bench = Bench::new();
    let tile = TileId::random().expect("random numbers");
    let seat = Seat {
        tile,
        session: bench.commands.focused(),
        name: "Shell".to_owned(),
        preset: Preset::Shell,
        host: None,
    };
    let token = Token::random().expect("random numbers");
    let _shown = bench.commands.agents().sit(seat, token).expect("there is room");
    assert!(bench.commands.agents_here().is_empty(), "it is no agent to ask");
    let refused = bench.commands.hand_over(tile, stretch(&bench, "I2C1"));
    assert_eq!(refused, Err(HandOverError::Shell));
}

#[test]
fn of_many_lanes_all_are_counted_and_few_are_read() {
    let bench = Bench::new();
    let tracks: Vec<TrackId> = (0..2_000).map(TrackId).collect();
    let asked = Cell::new(0_usize);
    let known = |track: TrackId| {
        asked.set(asked.get() + 1);
        format!("L{}", track.0)
    };
    let what = bench.commands.handed(&tracks, known, Some(span())).expect("a span is always something");
    assert_eq!(what.what, "L0, L1, L2 and 1997 other lanes, 12.4 to 13.1 ms");
    assert!(asked.get() <= 64, "the window waited for the names of {} lanes", asked.get());
}

/// The agent tile with the notices of its window, as the app draws them.
fn window(bench: &Bench) -> Harness<'static, AgentWidget> {
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let commands = bench.commands.clone();
    let mut cx = None;
    let ui = move |widget: &mut AgentWidget, ui: &mut egui::Ui| {
        let cx = cx.get_or_insert_with(|| {
            let cx = sw_panels::context(commands.clone(), runtime.clone(), (ui.ctx().clone(), None));
            widget.init(&cx);
            cx
        });
        widget.logic(cx);
        widget.ui(ui, cx, egui::Id::unique("tile"));
        sw_panels::notice::show(ui.ctx());
    };
    let mut h = sw_ui_testkit::settled(egui::vec2(760.0, 480.0), manual, ui, AgentWidget::default());
    ve_theme::setup(&h.ctx);
    h.run_steps(4);
    h
}

/// Presses or releases the primary button at `at`.
fn button(h: &mut Harness<'static, AgentWidget>, at: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
}

/// Drags `load` from outside the tile, as from a lane of the timeline, to `over`, and holds it there.
fn carry_to(h: &mut Harness<'static, AgentWidget>, load: Load, over: Pos2) -> Arc<Carried> {
    let outside = Pos2::new(1_200.0, over.y);
    h.hover_at(outside);
    button(h, outside, true);
    let held = carry::carry(&h.ctx, load);
    h.hover_at(over);
    h.run_steps(2);
    held
}

/// The middle of what is labelled `label`.
fn middle(h: &Harness<'static, AgentWidget>, label: &str) -> Pos2 {
    h.get_by_label(label).rect().center()
}

/// The text on the tile's screen; empty while there is none.
fn screen(h: &Harness<'static, AgentWidget>) -> String {
    h.query_by_label("Terminal").and_then(|screen| screen.accesskit_node().value()).unwrap_or_default()
}

/// Waits until the tile's screen shows `text`.
fn shows(h: &mut Harness<'static, AgentWidget>, text: &str) {
    until(text, || {
        h.step();
        screen(h).contains(text).then_some(())
    });
}

/// Types `line` into the terminal, and Enter.
fn type_line(h: &mut Harness<'static, AgentWidget>, line: &str) {
    h.get_by_label("Terminal").focus();
    h.run_steps(2);
    h.event(Event::Text(line.to_owned()));
    h.key_press(Key::Enter);
    h.run_steps(2);
}

/// The tile of the one program that runs.
fn the_tile(bench: &Bench) -> TileId {
    bench.commands.agents().seats().first().expect("a program runs").tile
}

#[test]
fn a_menu_of_the_agent_is_not_answered_by_a_hand_over() {
    let bench = Bench::new();
    let mut h = bench.tile();
    crate::tile::start_fake(&mut h);
    type_line(&mut h, "menu");
    shows(&mut h, "pick y or n");
    let refused = bench.commands.hand_over(the_tile(&bench), stretch(&bench, "I2C1"));
    assert_eq!(refused, Err(HandOverError::Tell(TellError::Busy)));

    type_line(&mut h, "y");
    shows(&mut h, "got y");
    assert!(!screen(&h).contains("[sw:"), "the menu read nothing but the person's key: {}", screen(&h));
    bench.commands.hand_over(the_tile(&bench), stretch(&bench, "I2C1")).expect("the prompt is back");
    shows(&mut h, "I2C1, 12.4 to 13.1 ms]");
}

#[test]
fn a_lane_dropped_on_the_tile_is_on_the_prompt_and_the_person_types_on() {
    let bench = Bench::new();
    let mut h = bench.tile();
    crate::tile::start_fake(&mut h);
    let over = middle(&h, "Terminal");
    let held = carry_to(&mut h, load(&bench, "I2C1"), over);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Copy, "the tile takes it");
    assert!(!held.is_taken(), "not before the release");
    button(&mut h, over, false);
    assert!(held.is_taken(), "the timeline is told to put its lanes back");
    shows(&mut h, "[sw:1 I2C1, 12.4 to 13.1 ms]");
    assert!(h.get_by_label("Terminal").is_focused(), "no click is needed to go on");
    h.event(Event::Text("what broke?".to_owned()));
    shows(&mut h, "what broke?");
    assert!(!screen(&h).contains("got "), "nothing was sent for the person");
}

#[test]
fn what_a_script_says_covers_no_row_of_the_terminal_and_leaves_it_the_keyboard() {
    let bench = Bench::new();
    let mut h = window(&bench);
    crate::tile::start_fake(&mut h);
    h.get_by_label("Terminal").focus();
    h.run_steps(2);
    sw_panels::notice::say(&h.ctx, "greets", "3V3 dipped");
    // the first pass measures the notice and paints nothing, yet its label is there to find
    h.step();
    for _ in 0..8 {
        h.step();
        let rows = h.get_by_label("Terminal").rect();
        let toast = h.query_by_label("3V3 dipped").map(|toast| toast.rect());
        assert!(toast.is_none_or(|toast| !toast.intersects(rows)), "{toast:?} over {rows:?}");
    }
    assert!(h.get_by_label("Terminal").is_focused(), "the person types on");
}

#[test]
fn a_hand_over_from_a_menu_gives_the_terminal_the_keyboard() {
    let bench = Bench::new();
    let mut h = bench.tile();
    crate::tile::start_fake(&mut h);
    h.ctx.memory_mut(|memory| {
        if let Some(id) = memory.focused() {
            memory.surrender_focus(id);
        }
    });
    h.run_steps(2);
    assert!(!h.get_by_label("Terminal").is_focused());
    carry::give_keys(&h.ctx, the_tile(&bench));
    h.run_steps(2);
    assert!(h.get_by_label("Terminal").is_focused());
}

/// The agent of the tile makes a call that waits for the person: the strip stands above the terminal.
fn waiting_call(bench: &Bench) -> Waiter {
    let seat = bench.commands.agents().seats().first().expect("a program runs").clone();
    let (actors, now, connection) = (bench.commands.actors(), bench.commands.now(), Connection(900));
    let joining = Joining {
        name: &seat.name,
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    actors
        .join_named(connection, (&joining, Tile::here(seat.tile.0)), now)
        .expect("the tile's agent joins");
    let call = Call {
        connection,
        device: Device::Role { name: "pw0", key: None },
        path: "devices.pw0.plug.vbus_cycle",
        args: &(r#"{"off_ms":250}"#, Bytes::new(0)),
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

#[test]
fn a_drop_on_the_strip_under_the_terminal_counts() {
    let bench = Bench::new();
    let mut h = bench.tile();
    crate::tile::start_fake(&mut h);
    let _call = waiting_call(&bench);
    h.run_steps(2);
    let over = middle(&h, "waiting for you");
    let held = carry_to(&mut h, load(&bench, "I2C1"), over);
    button(&mut h, over, false);
    assert!(held.is_taken(), "the strip is part of the agent's tile");
    shows(&mut h, "[sw:1 I2C1, 12.4 to 13.1 ms]");
}

#[test]
fn a_drop_on_an_ended_agent_says_so() {
    let bench = Bench::new();
    let mut h = window(&bench);
    crate::tile::start_fake(&mut h);
    type_line(&mut h, "quit 3");
    until("the end in the tile", || {
        h.step();
        h.query_by_label_contains("ended with exit code 3").map(drop)
    });
    let over = h.get_by_label_contains("ended with exit code 3").rect().center();
    let held = carry_to(&mut h, load(&bench, "I2C1"), over);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::NotAllowed);
    button(&mut h, over, false);
    assert!(held.is_taken(), "the lanes go back");
    assert!(h.query_by_label("Not handed over").is_some());
    assert!(h.query_by_label("the agent has ended").is_some());
}

#[test]
fn a_lane_without_data_dropped_on_the_tile_says_why_nothing_came() {
    let bench = Bench::new();
    let mut h = window(&bench);
    crate::tile::start_fake(&mut h);
    let over = middle(&h, "Terminal");
    let empty = Load { what: Err("the lane holds no data".to_owned()), aside: None };
    let held = carry_to(&mut h, empty, over);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::NotAllowed);
    button(&mut h, over, false);
    assert!(held.is_taken(), "the lanes go back");
    assert!(h.query_by_label("Not handed over").is_some());
    assert!(h.query_by_label("the lane holds no data").is_some());
    assert!(!screen(&h).contains("[sw:"), "{}", screen(&h));
}

#[test]
fn one_lane_of_several_dragged_goes_over_and_a_notice_says_so() {
    let bench = Bench::new();
    let mut h = window(&bench);
    crate::tile::start_fake(&mut h);
    let over = middle(&h, "Terminal");
    let one = Load { aside: Some("I2C1 alone".to_owned()), ..load(&bench, "I2C1") };
    carry_to(&mut h, one, over);
    button(&mut h, over, false);
    shows(&mut h, "[sw:1 I2C1, 12.4 to 13.1 ms]");
    assert!(h.query_by_label("One lane handed over").is_some());
    assert!(h.query_by_label("I2C1 alone").is_some());
    assert!(h.query_by_label("Not handed over").is_none());
}
