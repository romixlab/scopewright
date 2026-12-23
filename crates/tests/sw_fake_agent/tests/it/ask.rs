//! A lane or a stretch handed to the agent of a tile (AI-29).

use crate::{Bench, Fake, until};
use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_agent::{Preset, Seat, TellError, TileId, Token};
use sw_agent_ui::AgentWidget;
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_api_types::{SessionTime, TargetOwned, TimeRange, TrackId};
use sw_commands::{HandOver, HandOverError};
use sw_panels::carry;

/// The span from 12.4 to 13.1 ms.
fn span() -> TimeRange {
    let at = |micros: i64| SessionTime::new(Nanos::new(micros * 1_000));
    TimeRange::new(at(12_400), at(13_100)).expect("start before end")
}

/// What the timeline hands over of the span on a lane called `lane`, of a track no run holds.
fn stretch(bench: &Bench, lane: &str) -> HandOver {
    let lanes = [(TrackId(1), lane.to_owned())];
    bench.commands.handed(&lanes, Some(span())).expect("a span is always something")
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
    };
    let token = Token::random().expect("random numbers");
    let _shown = bench.commands.agents().sit(seat, token).expect("there is room");
    assert!(bench.commands.agents_here().is_empty(), "it is no agent to ask");
    let refused = bench.commands.hand_over(tile, stretch(&bench, "I2C1"));
    assert_eq!(refused, Err(HandOverError::Shell));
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

#[test]
fn a_lane_dropped_on_the_tile_is_on_the_prompt() {
    let bench = Bench::new();
    let mut h = bench.tile();
    crate::tile::start_fake(&mut h);
    let terminal = h.get_by_label("Terminal").rect();
    // The press lies outside the tile, as on a lane of the timeline.
    let (outside, over) = (Pos2::new(terminal.right() + 400.0, terminal.center().y), terminal.center());
    h.hover_at(outside);
    button(&mut h, outside, true);
    let held = carry::carry(&h.ctx, stretch(&bench, "I2C1"));
    h.hover_at(over);
    h.run_steps(2);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Copy, "the tile takes it");
    assert!(!held.is_taken(), "not before the release");
    button(&mut h, over, false);
    assert!(held.is_taken(), "the timeline is told to put its lanes back");
    until("the line on the prompt", || {
        h.step();
        h.get_by_label("Terminal")
            .accesskit_node()
            .value()
            .filter(|text| text.contains("[sw:1 I2C1, 12.4 to 13.1 ms]"))
    });
}
