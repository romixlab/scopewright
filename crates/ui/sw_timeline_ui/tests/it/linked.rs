//! A cursor put in the timeline that plays a lane of files seeks the player, or lets it go off the lane (FILE-9); one put
//! in another timeline leaves it alone.

use crate::runs::{FILE_NS, FIRST_NS, Pick, SECOND_NS, click_at, cursor_at, first, panel};
use crate::views::beside;
use crate::{Side, State};
use egui::Key;
use egui_kittest::Harness;
use sw_api_types::TrackId;
use sw_timeline_ui::TimelinePanel;

/// How far the playhead may move past a seek in the frames it takes: the fake device takes no sound, so none.
const MOVED_NS: i64 = 50_000_000;

/// The timeline beside the first.
fn second(s: &State) -> &TimelinePanel {
    match &s.side {
        Some(Side::Timeline(timeline)) => timeline,
        _ => panic!("a second timeline beside the first"),
    }
}

/// The cursor of the timeline `pick` gives, in nanoseconds.
fn cursor(h: &Harness<'_, State>, pick: Pick) -> i64 {
    pick(h.state()).cursor().expect("the cursor is set").0
}

/// Where session time `ns` stands on the lane of `track` in the timeline `pick` gives, as it shows now: playing moves
/// the view.
fn shown_at(h: &Harness<'_, State>, (pick, track): (Pick, TrackId), ns: i64) -> f32 {
    let panel = pick(h.state());
    let lane = panel.lane_rect(track).expect("the lane is on screen");
    let window = panel.window().expect("the view is drawn");
    let (start, end) = (window.start().value, window.end().value);
    #[expect(clippy::cast_precision_loss, reason = "a time of seconds")]
    let at = (ns - window.anchor().tick.0) as f64 / 1e9;
    #[expect(clippy::cast_possible_truncation, reason = "a part of the window")]
    let part = ((at - start) / (end - start)) as f32;
    lane.left() + lane.width() * part
}

#[test]
fn a_click_seeks_the_lane_playing_in_its_own_timeline_alone() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _device, track) = panel(dir.path());
    beside(&mut h, Side::Timeline(Box::default()));
    cursor_at(&mut h, (first, track), FIRST_NS + FILE_NS / 2);
    h.key_press(Key::Space);
    h.step();
    assert!(h.state().panel.plays(), "Space plays the lane");

    let before = cursor(&h, first);
    let there = shown_at(&h, (second, track), SECOND_NS + FILE_NS / 4);
    let elsewhere = click_at(&mut h, (second, track), there);
    h.run_steps(2);
    assert!(h.state().panel.plays(), "a click in the other timeline leaves it playing");
    let after = cursor(&h, first);
    assert!(
        (before..before + MOVED_NS).contains(&after),
        "and where it was, {before}, not at {elsewhere}: {after}"
    );

    let inside = shown_at(&h, (first, track), SECOND_NS + FILE_NS / 4);
    #[expect(clippy::cast_possible_truncation, reason = "a time of seconds")]
    let at = click_at(&mut h, (first, track), inside) as i64;
    assert!((SECOND_NS..SECOND_NS + FILE_NS).contains(&at), "the click lands in the second file: {at}");
    h.run_steps(2);
    assert!(h.state().panel.plays(), "a seek within the lane plays on");
    let sought = cursor(&h, first);
    assert!((at..at + MOVED_NS).contains(&sought), "it seeks to {at}: {sought}");

    let past = first(h.state()).lane_rect(track).expect("the lane is on screen").right() - 2.0;
    #[expect(clippy::cast_possible_truncation, reason = "a time of seconds")]
    let at = click_at(&mut h, (first, track), past) as i64;
    assert!(at > SECOND_NS + FILE_NS, "the click lands past the lane: {at}");
    h.run_steps(2);
    assert!(!h.state().panel.plays(), "a cursor off the lane lets the player go");
    assert_eq!(cursor(&h, first), at, "the cursor stays where the click put it, not at the lane's end");
}
