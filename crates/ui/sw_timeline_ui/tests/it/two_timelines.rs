//! Two timelines of one project side by side: the keys, the SpaceMouse and the bar's transport go to the active one,
//! and each keeps its own window, playhead and play.

use crate::runs::{FILE_NS, FIRST_NS, Pick, SECOND_NS, cursor_at, first, panel_on};
use crate::views::beside;
use crate::{Side, State};
use egui::{Key, vec2};
use egui_kittest::Harness;
use eventfull_time::FloatSecs;
use eventfull_view::{ManualPlayClock, Window};
use std::sync::Arc;
use sw_api_types::TrackId;
use sw_timeline_ui::{Puck, TimelinePanel, give_puck};

/// The timeline beside the first.
fn second(s: &State) -> &TimelinePanel {
    match &s.side {
        Some(Side::Timeline(timeline)) => timeline,
        _ => panic!("a second timeline beside the first"),
    }
}

/// Two timelines over two files, both playheads on `clock`.
fn two(dir: &std::path::Path, clock: &ManualPlayClock) -> (Harness<'static, State>, TrackId) {
    let (mut h, device, track) = panel_on(dir, clock);
    let mut other = TimelinePanel::default();
    other.set_sound_out(device, Arc::new(ManualPlayClock::new()));
    other.set_play_clock(Arc::new(clock.clone()));
    beside(&mut h, Side::Timeline(Box::new(other)));
    (h, track)
}

fn cursor(h: &Harness<'_, State>, pick: Pick) -> Option<i64> {
    pick(h.state()).cursor().map(|at| at.0)
}

fn window(h: &Harness<'_, State>, pick: Pick) -> Window {
    pick(h.state()).window().expect("the view is drawn")
}

#[test]
fn space_plays_only_the_timeline_clicked_last() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let clock = ManualPlayClock::new();
    let (mut h, track) = two(dir.path(), &clock);
    cursor_at(&mut h, (first, track), FIRST_NS + FILE_NS / 2);
    let left = cursor(&h, first);
    cursor_at(&mut h, (second, track), SECOND_NS + FILE_NS / 2);
    assert_eq!(cursor(&h, first), left, "a click in the second leaves the first's playhead");

    h.key_press(Key::Space);
    h.run_steps(2);
    assert!(second(h.state()).plays(), "the timeline clicked last plays");
    assert!(!first(h.state()).plays(), "the first, drawn before it, does not");

    cursor_at(&mut h, (first, track), FIRST_NS + FILE_NS / 2);
    assert!(second(h.state()).plays(), "a click in the first leaves the second playing");
    h.key_press(Key::Space);
    h.run_steps(3);
    assert!(first(h.state()).plays(), "Space plays the first now");
    assert!(!second(h.state()).plays(), "one timeline sounds at a time");
}

#[test]
fn each_timeline_keeps_its_window_and_the_puck_moves_the_active_one() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, track) = two(dir.path(), &ManualPlayClock::new());
    assert_eq!(window(&h, second), window(&h, first), "a new timeline opens where the active one is");
    cursor_at(&mut h, (second, track), FIRST_NS + FILE_NS / 2);
    let before = window(&h, first);
    give_puck(&h.ctx, Puck { pan_px_per_s: vec2(-600.0, 0.0), zoom_per_s: 2.0 });
    h.run_steps(2);
    assert_eq!(window(&h, first), before, "the first stays");
    assert!(window(&h, second).span().get() < before.span().get(), "the second zoomed in");

    // A tile saved and opened again stands where it stood.
    let kept = serde_json::to_string(second(h.state())).expect("the tile is saved");
    let (span, at) = (window(&h, second).span(), cursor(&h, second));
    let again: TimelinePanel = serde_json::from_str(&kept).expect("the tile is read");
    beside(&mut h, Side::Timeline(Box::new(again)));
    let near = |a: FloatSecs, b: FloatSecs| (a.get() - b.get()).abs() < 1e-8;
    assert!(near(window(&h, second).span(), span), "it opens at its own zoom: {:?}", window(&h, second));
    assert_eq!(cursor(&h, second), at, "with its own playhead");
    assert_eq!(window(&h, first), before, "and the first stays");

    // One an earlier open of the project saved at a millisecond shows all of it, whatever the timeline beside it shows.
    let mut earlier: serde_json::Value = serde_json::from_str(&kept).expect("the tile's state");
    earlier["places"][0]["clock"] = serde_json::json!(7);
    earlier["places"][0]["span"] = serde_json::json!(1_000_000);
    let again: TimelinePanel = serde_json::from_value(earlier).expect("the tile is read");
    beside(&mut h, Side::Timeline(Box::new(again)));
    let whole = window(&h, second);
    let files = (SECOND_NS + FILE_NS - FIRST_NS) as f64 / 1e9;
    assert!((files..=files * 1.2).contains(&whole.span().get()), "both files with a margin: {whole:?}");
    assert_eq!(cursor(&h, second), at, "its playhead is where it was saved");
}
