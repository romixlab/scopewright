//! The settings of the light on what the pointer is over (TL-365) reach the lanes of every window, in its next frame.

use crate::State;
use crate::bursts::with_bursts;
use egui::pos2;
use egui_kittest::Harness;
use sw_across::Across;
use sw_api_types::TrackId;
use sw_settings::TimelineSettings;
use sw_timeline_ui::{give_spotlight, shown_span};

/// The second click of the sound of [with_bursts], in seconds of the session: a burst alone.
const BURST_S: f64 = 4.0;

/// The pixels of `track`'s lane as the window draws it now.
fn lane(h: &mut Harness<'_, State>, track: TrackId) -> Vec<u8> {
    let rect = h.state().panel.lane_rect(track).expect("the lane is on screen");
    let image = h.render().expect("the window renders");
    let rows = rect.y_range();
    let row = 4 * image.width() as usize;
    let lines = image.as_raw().chunks_exact(row).zip(0_u16..);
    lines.filter(|(_, y)| rows.contains(f32::from(*y))).flat_map(|(line, _)| line).copied().collect()
}

/// Where the burst lies on the lane of `track`.
fn burst_at(h: &Harness<'_, State>, track: TrackId) -> egui::Pos2 {
    let rect = h.state().panel.lane_rect(track).expect("the lane is on screen");
    let lanes = h.state().panel.lanes_rect().expect("the lanes are drawn");
    let (from, to) = shown_span(&h.ctx).expect("a timeline draws");
    let secs = |t: sw_api_types::SessionTime| t.get().get() as f64 / 1e9;
    let share = (BURST_S - secs(from)) / (secs(to) - secs(from));
    pos2(lanes.left() + lanes.width() * share as f32, rect.center().y)
}

/// Two windows of one app, the pointer in each at rest over its lane of bursts: the setting given in the first turns
/// the light of both off and on again, each time in the next frame.
#[test]
fn the_spotlight_goes_off_and_on_in_two_windows_at_once() {
    let dirs = [(); 2].map(|()| tempfile::tempdir().expect("a scratch folder"));
    let mut windows = dirs.each_ref().map(|dir| {
        let (h, _commands, _, info) = with_bursts(dir.path());
        (h, info.output.track)
    });
    let across = Across::of(&windows[0].0.ctx);
    let _joined = windows.each_ref().map(|(h, _)| across.join(&h.ctx));
    let first = windows[0].0.ctx.clone();
    give_spotlight(&first, TimelineSettings::default());
    for (h, track) in &mut windows {
        let at = burst_at(h, *track);
        h.hover_at(at);
        h.run_steps(30);
    }
    let lit = windows.each_mut().map(|(h, track)| lane(h, *track));
    for (on, same) in [(false, false), (true, true)] {
        give_spotlight(&first, TimelineSettings { spotlight: on, ..TimelineSettings::default() });
        for ((h, track), lit) in windows.iter_mut().zip(&lit) {
            h.step();
            assert_eq!(lane(h, *track) == *lit, same, "the light is on: {on}");
        }
    }
}
