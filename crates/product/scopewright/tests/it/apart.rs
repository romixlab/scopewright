//! OS windows on threads of their own, in a headless sway (PLAT-8, vhrd_egui PLT-25): a project whose timeline is heavy
//! does not slow the main window (`examples/windows_apart.rs`), and a popped-out tile draws by itself, with no input
//! (`examples/tiles_apart.rs`), also while the main window is hidden and only its logic runs, slowly.

use crate::headless::{DISPLAYS, FAST_DISPLAYS, Main, Rates, Screen, measure, measure_on};

#[test]
fn a_project_window_slow_to_draw_leaves_the_main_one_at_the_displays_rate() {
    measure(("windows_apart", &["8", "100", "1"]), "project", |rates| {
        DISPLAYS.contains(&rates.main) && (1.0..10.0).contains(&rates.part)
    });
}

#[test]
fn a_popped_out_xy_view_draws_a_recording_at_the_displays_rate() {
    measure(("tiles_apart", &["record", "apart"]), "tile", |rates| {
        DISPLAYS.contains(&rates.part) && rates.gap <= GAP_MAX_MS
    });
}

#[test]
fn a_popped_out_xy_view_follows_the_playhead_at_the_displays_rate() {
    measure(("tiles_apart", &["play", "apart"]), "tile", |rates| {
        DISPLAYS.contains(&rates.part) && rates.gap <= GAP_MAX_MS
    });
}

/// The demo loop's own XY view draws the scene that plays in the main window.
#[test]
fn the_demos_popped_out_xy_view_draws_its_scene_at_the_displays_rate() {
    measure(("tiles_apart", &["demo", "apart"]), "tile", |rates| {
        DISPLAYS.contains(&rates.part) && rates.gap <= GAP_MAX_MS
    });
}

#[test]
fn a_popped_out_xy_view_at_rest_is_not_drawn() {
    measure(("tiles_apart", &["rest", "apart"]), "tile", |rates| rates.part == 0.0);
}

/// Whether the main window is hidden: it draws nothing, and its logic runs, at most as often as a hidden window's does.
fn hidden(rates: &Rates) -> bool {
    rates.main == 0.0 && rates.logic.is_some_and(|logic| logic <= HIDDEN_LOGIC_MAX)
}

/// The most times a second that a hidden window's logic runs: once in 100 ms, and a little for a line's own jitter.
const HIDDEN_LOGIC_MAX: f64 = 12.0;
/// The longest a view may stand still while it plays: well under a tick of the hidden main window, 100 ms.
const GAP_MAX_MS: f64 = 60.0;

/// Measures the popped-out XY view on `screen`, its main window hidden: it draws at one of `display`'s rates, with no gap.
fn follows_a_hidden_main_window(what: &str, screen: Screen, display: &std::ops::Range<f64>) {
    measure_on(screen, ("tiles_apart", &[what, "apart"]), "tile", |rates| {
        hidden(&rates) && display.contains(&rates.part) && rates.gap <= GAP_MAX_MS
    });
}

#[test]
fn a_popped_out_xy_view_plays_on_while_the_main_window_is_on_another_workspace() {
    follows_a_hidden_main_window("play", Screen { hz: 60, main: Main::Elsewhere }, &DISPLAYS);
}

#[test]
fn a_popped_out_xy_view_plays_on_at_120_hz_while_the_main_window_is_on_another_workspace() {
    follows_a_hidden_main_window("play", Screen { hz: 120, main: Main::Elsewhere }, &FAST_DISPLAYS);
}

#[test]
fn a_popped_out_xy_view_plays_on_in_a_tab_before_the_main_window() {
    follows_a_hidden_main_window("play", Screen { hz: 60, main: Main::TabBehind }, &DISPLAYS);
}

#[test]
fn a_popped_out_xy_view_draws_a_recording_while_the_main_window_is_hidden() {
    follows_a_hidden_main_window("record", Screen { hz: 60, main: Main::Elsewhere }, &DISPLAYS);
}

/// With no window that shows the playhead, playback goes on at the slow rate of a hidden window.
#[test]
fn a_hidden_main_window_plays_on_slowly_with_no_view_in_sight() {
    let screen = Screen { hz: 60, main: Main::Elsewhere };
    measure_on(screen, ("tiles_apart", &["play", "main"]), "tile", |rates| {
        hidden(&rates) && rates.part == 0.0 && rates.logic.is_some_and(|logic| logic >= 1.0)
    });
}

#[test]
fn a_popped_out_xy_view_plays_on_while_the_main_window_is_on_no_output() {
    follows_a_hidden_main_window("play", Screen { hz: 60, main: Main::Scratchpad }, &DISPLAYS);
}

/// Two channels of a dongle's converter are recorded, each read many times in a frame.
#[test]
fn a_popped_out_table_follows_a_live_value_while_the_main_window_is_hidden() {
    for main in [Main::Elsewhere, Main::Scratchpad] {
        follows_a_hidden_main_window("values", Screen { hz: 60, main }, &DISPLAYS);
    }
}
