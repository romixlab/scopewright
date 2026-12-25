//! The commentary lane (TL-11): it stands under the ruler from the first frame with the project's threads, C on a
//! selection posts a thread as the person through the session's commands, and the card's Resolve goes the same way.

use crate::{PERSON, State, cycled, harness, settle};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_view::Selection;
use eventfull_view::shape::{Across, Shape, ShapeKind, ShapePiece};
use std::sync::Arc;
use sw_actors::actor_id;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Session as _, ThreadInfoOwned, ThreadQueryOwned, Threads as _};
use sw_api_types::{EntryRef, SHAPE_PIECES_MAX, SHAPE_POINTS_MAX, SessionTime, TargetOwned, TimeRange, TrackId};
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The session's threads, read through its commands.
fn threads(commands: &Commands, query: ThreadQueryOwned) -> Vec<ThreadInfoOwned> {
    let served = commands.clone().served();
    let page = futures_lite::future::block_on(served.session().threads().list(&CallContext::local(), query, None, 50));
    page.expect("the threads read").threads.into_inner()
}

/// A thread from 2 s to 3 s of session time, put through the session's commands as the person: its id.
fn commented(commands: &Commands, text: &str) -> EntryRef {
    let served = commands.clone().served();
    let range = TimeRange {
        start: SessionTime::new(Nanos::new(2_000_000_000)),
        end: SessionTime::new(Nanos::new(3_000_000_000)),
    };
    let targets = MaxLen::new(vec![TargetOwned::Range(range)]).expect("one target");
    let text = MaxLen::new(text.to_owned()).expect("short");
    let tags = MaxLen::new(Vec::new()).expect("none");
    futures_lite::future::block_on(served.session().threads().comment(&CallContext::local(), targets, text, tags)).expect("put")
}

/// Presses the primary button at `from`, moves to `to`, releases there; a frame each.
pub(crate) fn drag(h: &mut Harness<'_, State>, from: Pos2, to: Pos2) {
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(Event::PointerMoved(from));
    h.event(press(from, true));
    h.step();
    h.event(Event::PointerMoved(to));
    h.step();
    h.event(press(to, false));
    h.step();
}

fn key(h: &mut Harness<'_, State>, modifiers: Modifiers, key: Key) {
    h.key_press_modifiers(modifiers, key);
    h.step();
    h.step();
}

/// A few frames: the panel sends what waits and the lane reads the project again.
fn frames(h: &mut Harness<'_, State>) {
    for _ in 0..4 {
        h.step();
    }
}

/// A thread put before the panel opened shows on the lane, which stands under the ruler above the device lanes.
#[test]
fn the_lane_shows_the_projects_threads_under_the_ruler() {
    let commands = cycled();
    let lane = commands.who_lane(actor_id(PERSON)).expect("the person's act opened their lane");
    let root = commented(&commands, "vbus dips here");
    let mut h = harness(commands);
    settle(&mut h);
    let panel = &h.state().panel;
    let shown = panel.comments().expect("the lane is on by default");
    assert_eq!(shown.threads().len(), 1, "the thread put before");
    let lane_rect = panel.comment_lane_rect().expect("the lane on screen");
    let mark = panel.comment_mark_rect(root).expect("the thread's mark on the lane");
    assert!(lane_rect.contains_rect(mark), "inside the lane");
    let who = panel.lane_rect(lane).expect("the person's lane on screen");
    assert!(lane_rect.bottom() <= who.top(), "the lane above the device lanes");
    assert!(h.query_by_label("comment vbus dips here").is_some(), "the mark says what it is");
    h.snapshot_options("commentary_lane", &sw_ui_testkit::snapshot_options());
}

/// C on a selection opens the composer; Ctrl+Enter posts the thread as the person through `session.threads.comment`,
/// and the lane shows it once the project holds it. The card's Resolve resolves it through `session.threads.resolve`.
#[test]
fn a_thread_posted_on_the_lane_is_the_persons_through_the_commands() {
    let commands = cycled();
    let lane = commands.who_lane(actor_id(PERSON)).expect("the person's act opened their lane");
    let mut h = harness(commands.clone());
    settle(&mut h);
    let who = h.state().panel.lane_rect(lane).expect("the person's lane on screen");
    let x = |f: f32| who.left() + who.width() * f;
    drag(&mut h, pos2(x(0.2), who.center().y), pos2(x(0.3), who.center().y));
    h.hover_at(pos2(who.center().x, crate::SIZE[1] - 2.0));
    h.step();
    key(&mut h, Modifiers::NONE, Key::C);
    frames(&mut h);
    assert!(h.state().panel.comments().and_then(|c| c.draft()).is_some(), "C opens the composer");
    h.event(Event::Text("the act starts late".to_owned()));
    h.step();
    key(&mut h, Modifiers::COMMAND, Key::Enter);
    frames(&mut h);
    assert_eq!(h.state().panel.comment_failed(), None);

    let made = threads(&commands, ThreadQueryOwned::default());
    let [thread] = made.as_slice() else {
        panic!("one thread: {made:?}")
    };
    assert_eq!((thread.root.text.as_str(), thread.root.actor), ("the act starts late", actor_id(PERSON)));
    assert!(
        matches!(thread.targets.first(), Some(Some(TargetOwned::Stretch { .. }))),
        "on the selected stretch of the lane"
    );
    let root = thread.root.id;
    let mark = h.state().panel.comment_mark_rect(root).expect("the lane shows the thread");

    drag(&mut h, mark.center(), mark.center());
    h.step();
    h.get_by_label("Resolve").click();
    frames(&mut h);
    assert_eq!(h.state().panel.comment_failed(), None);
    let resolved = threads(&commands, ThreadQueryOwned { resolved: Some(true), ..Default::default() });
    assert_eq!(resolved.iter().map(|t| t.root.id).collect::<Vec<_>>(), [root], "resolved as the person");
}

/// A line of `points` points over a second of the lane of `track`.
fn line(track: TrackId, points: usize) -> ShapePiece {
    let span = TickSpan::new(Tick(2_000_000_000), Tick(3_000_000_000)).expect("in order");
    let part = |k: usize| k as f64 / (points - 1) as f64;
    let outline: Arc<[[f64; 2]]> = (0..points).map(|k| [part(k), 0.5]).collect();
    ShapePiece { track, span, across: Across::Lane(0.2, 0.8), outline }
}

/// Selects the shape of `pieces`, and writes `text` in the composer on it.
fn comment_on(h: &mut Harness<'_, State>, commands: &Commands, (pieces, text): (Vec<ShapePiece>, &str)) {
    let shape = Shape::new(ShapeKind::Stroke, pieces).expect("a line");
    let context = sw_timeline_ui::view_context(&h.ctx, commands.captures().clock().key());
    context.update(|shared| shared.selection = Selection::shaped(shape, [])).expect("selected");
    h.hover_at(pos2(crate::SIZE[0] / 2.0, crate::SIZE[1] - 2.0));
    h.run_steps(2);
    key(h, Modifiers::NONE, Key::C);
    frames(h);
    assert!(h.state().panel.comments().and_then(|c| c.draft()).is_some(), "C opens the composer");
    h.event(Event::Text(text.to_owned()));
    h.step();
    key(h, Modifiers::COMMAND, Key::Enter);
    frames(h);
}

/// A comment on a drawn shape goes to the session with the shape (TL-12), and the thread is about the lane it is on.
#[test]
fn a_comment_on_a_drawn_shape_is_sent_with_it() {
    let commands = cycled();
    let lane = commands.who_lane(actor_id(PERSON)).expect("the person's act opened their lane");
    let mut h = harness(commands.clone());
    settle(&mut h);
    comment_on(&mut h, &commands, (vec![line(lane, 16)], "this edge"));
    assert_eq!(h.state().panel.comment_failed(), None);
    let made = threads(&commands, ThreadQueryOwned::default());
    let [thread] = made.as_slice() else {
        panic!("one thread: {made:?}")
    };
    assert_eq!(thread.root.text.as_str(), "this edge");
    let is_on_lane = |target: &Option<TargetOwned>| match target {
        Some(TargetOwned::Stretch { track, .. } | TargetOwned::Track(track)) => track.track == lane,
        Some(TargetOwned::Shape(pieces)) => pieces.iter().all(|piece| piece.track.track == lane),
        _ => false,
    };
    assert!(thread.targets.iter().any(is_on_lane), "{:?}", thread.targets);
}

/// A line of more points than a command takes goes with fewer of them.
#[test]
fn a_comment_on_a_shape_of_too_many_points_is_sent_simplified() {
    let commands = cycled();
    let lane = commands.who_lane(actor_id(PERSON)).expect("the person's act opened their lane");
    let mut h = harness(commands.clone());
    settle(&mut h);
    comment_on(&mut h, &commands, (vec![line(lane, SHAPE_POINTS_MAX + 1)], "this edge"));
    assert_eq!(h.state().panel.comment_failed(), None);
    let made = threads(&commands, ThreadQueryOwned::default());
    assert_eq!(made.iter().map(|thread| thread.root.text.as_str()).collect::<Vec<_>>(), ["this edge"]);
}

/// A shape of more pieces than a command takes is refused on the composer's card with that reason, and nothing is sent.
#[test]
fn a_comment_on_a_shape_of_too_many_pieces_is_refused() {
    let commands = cycled();
    let lane = commands.who_lane(actor_id(PERSON)).expect("the person's act opened their lane");
    let mut h = harness(commands.clone());
    settle(&mut h);
    comment_on(&mut h, &commands, (vec![line(lane, 2); SHAPE_PIECES_MAX + 1], "this edge"));
    assert!(h.query_by_label_contains("crosses too many lanes").is_some(), "the card says why");
    assert!(threads(&commands, ThreadQueryOwned::default()).is_empty());
}
