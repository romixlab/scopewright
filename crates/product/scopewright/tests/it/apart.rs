//! OS windows on threads of their own, in a headless sway (PLAT-8, vhrd_egui PLT-25): a project whose timeline is heavy
//! does not slow the main window (`examples/windows_apart.rs`), and a popped-out tile draws by itself, with no input
//! (`examples/tiles_apart.rs`).

use crate::headless::{DISPLAYS, measure};

#[test]
fn a_project_window_slow_to_draw_leaves_the_main_one_at_the_displays_rate() {
    measure(("windows_apart", &["8", "100", "1"]), "project", |rates| {
        DISPLAYS.contains(&rates.main) && (1.0..10.0).contains(&rates.part)
    });
}

#[test]
fn a_popped_out_xy_view_draws_a_recording_at_the_displays_rate() {
    measure(("tiles_apart", &["record", "apart"]), "tile", |rates| DISPLAYS.contains(&rates.part));
}

#[test]
fn a_popped_out_xy_view_follows_the_playhead_at_the_displays_rate() {
    measure(("tiles_apart", &["play", "apart"]), "tile", |rates| DISPLAYS.contains(&rates.part));
}

/// The demo loop's own XY view draws the scene that plays in the main window.
#[test]
fn the_demos_popped_out_xy_view_draws_its_scene_at_the_displays_rate() {
    measure(("tiles_apart", &["demo", "apart"]), "tile", |rates| DISPLAYS.contains(&rates.part));
}

#[test]
fn a_popped_out_xy_view_at_rest_is_not_drawn() {
    measure(("tiles_apart", &["rest", "apart"]), "tile", |rates| rates.part == 0.0);
}
