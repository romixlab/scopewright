//! A cursor put in another timeline while a lane of files plays seeks the player, or lets it go off the lane
//! (FILE-9): each panel takes in the linked cursor before its player reads it.

use crate::runs::{FILE_NS, FIRST_NS, Pick, SECOND_NS, click_at, cursor_at, first, panel};
use crate::views::beside;
use crate::{Side, State};
use egui::Key;
use egui_kittest::Harness;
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

#[test]
fn a_click_in_another_timeline_seeks_the_lane_playing_or_lets_it_go_off_the_lane() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _device, track) = panel(dir.path());
    beside(&mut h, Side::Timeline(Box::default()));
    // Where a click on the second timeline lands inside the second file, and past the lane's end.
    let inside = cursor_at(&mut h, (second, track), SECOND_NS + FILE_NS / 2);
    let lane = second(h.state()).lane_rect(track).expect("the lane is on screen");
    let past = lane.right() - 2.0;
    cursor_at(&mut h, (first, track), FIRST_NS + FILE_NS / 2);
    h.key_press(Key::Space);
    h.step();
    assert!(h.state().panel.plays(), "Space plays the lane");

    let at = click_at(&mut h, (second, track), inside);
    #[expect(clippy::cast_possible_truncation, reason = "a time of seconds")]
    let at = at as i64;
    assert!((SECOND_NS..SECOND_NS + FILE_NS).contains(&at), "the click lands in the second file: {at}");
    h.run_steps(2);
    assert!(h.state().panel.plays(), "a seek within the lane plays on");
    let sought = cursor(&h, first);
    assert!((at..at + MOVED_NS).contains(&sought), "the playing timeline seeks to {at}, not back: {sought}");

    let at = click_at(&mut h, (second, track), past);
    #[expect(clippy::cast_possible_truncation, reason = "a time of seconds")]
    let at = at as i64;
    assert!(at > SECOND_NS + FILE_NS, "the click lands past the lane: {at}");
    h.run_steps(2);
    assert!(!h.state().panel.plays(), "a cursor off the lane lets the player go");
    assert_eq!(cursor(&h, first), at, "the cursor stays where the click put it, not at the lane's end");
}
