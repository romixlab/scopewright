//! The commentary lane (TL-11): it stands under the ruler from the first frame with the project's threads, C on a
//! selection posts a thread as the person through the session's commands, and the card's Resolve goes the same way.

use crate::{PERSON, State, cycled, harness, settle};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_actors::actor_id;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Session as _, ThreadInfoOwned, ThreadQueryOwned, Threads as _};
use sw_api_types::{EntryRef, SessionTime, TargetOwned, TimeRange};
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
