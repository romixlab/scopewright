//! Headless UI tests through `egui_kittest`: the real `App`, widgets found through `AccessKit`, wgpu image snapshots.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

use egui::vec2;
use egui_kittest::{Harness, kittest::Queryable};

use scopewright::{App, DISPLAY_NAME};

/// A build that never changes, so the snapshot does not move with the commit or the clock.
const BUILD: ve_basics::BuildInfo = ve_basics::BuildInfo {
    name: "scopewright",
    version: "0.0.0",
    git_sha: "0000000",
    build_time: "unknown",
    debug: false,
    commit_unix: None,
};

/// The app at a fixed window size, with the same setup `main` does.
fn harness() -> Harness<'static, App> {
    Harness::builder().with_size(vec2(900.0, 600.0)).build_eframe(|cc| {
        ve_theme::setup(&cc.egui_ctx);
        ve_basics::setup_labels(&cc.egui_ctx);
        App::new(cc, None, BUILD)
    })
}

#[test]
fn shows_name_and_build_info() {
    let mut h = harness();
    h.run();
    h.get_by_label(DISPLAY_NAME);
    // the version badge opens the app menu: name, build, reset storage to defaults
    h.get_by_label(ve_basics::BADGE_HOVER).click();
    h.run();
    h.get_by_label(BUILD.version);
    h.get_by_label("Reset storage to defaults…");
}

#[test]
fn empty_state_says_no_device() {
    let mut h = harness();
    h.run();
    h.get_by_label("No device connected");
}

#[test]
fn main_window_snapshot() {
    let mut h = harness();
    h.run();
    h.snapshot("main_window");
}
