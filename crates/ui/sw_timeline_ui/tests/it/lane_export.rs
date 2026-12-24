//! "Export…" in a lane's menu (FILE-15): the export window lists every kind of export, and says of one that is off why.

use crate::session::TestSession;
use crate::sound::{RATE, opened_in, person_at_held};
use crate::spectrogram::{choose, choose_far, open_menu};
use crate::spectrum::tone;
use crate::{State, harness_stepped, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_timeline_ui::TimelinePanel;

/// Room for the whole export window.
const SIZE: [f32; 2] = [1100.0, 900.0];
/// Against a hang only: a call answers within a few frames.
const FRAMES_MAX: usize = 200;

/// Whether the button `label` is there and cannot be clicked.
fn is_off(h: &Harness<'_, State>, label: &str) -> bool {
    h.query_by_label(label).is_some_and(|node| node.accesskit_node().is_disabled())
}

#[test]
fn a_lanes_menu_opens_the_window_with_each_kind_of_export() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (actors, clock) = person_at_held();
    let commands = TestSession::on_files(actors, clock, sw_paths::Folders::under(dir.path().to_owned()));
    let track = opened_in(&commands, dir.path(), RATE, &tone());
    let mut h = harness_stepped(commands, TimelinePanel::default(), (SIZE, 1.0 / 60.0));
    settle(&mut h);
    open_menu(&mut h, track);
    choose_far(&mut h, "Export…");
    for _ in 0..FRAMES_MAX {
        if h.query_by_label("Levels").is_some() {
            break;
        }
        h.step();
    }
    h.run_steps(3);
    for kind in ["Frames", "Levels"] {
        assert!(is_off(&h, kind), "a sound has no {kind}");
    }
    assert!(h.query_by_label("Samples").is_some() && h.query_by_label("Items").is_some());
    h.snapshot_options("lane_export", &sw_ui_testkit::snapshot_options());
    choose(&mut h, "Close");
    h.run_steps(3);
    assert!(h.query_by_label("Levels").is_none(), "closed");
}
