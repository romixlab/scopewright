//! The scripts tied to places of the timeline (SCR-13): what the panel gives their part of it, [ScriptTrack], in a frame.

use crate::drawn::{Drawn, Menus, Now};
use eventfull_timeline::widget::LaneActionChosen;
use sw_commands::Commands;
use sw_panels::Api;
use sw_script_track_ui::{ScriptTrack, Stage};

/// The menus of a lane and of the selection, with the entries that put a script on a lane.
pub(crate) fn on_lanes(scripts: &ScriptTrack, (lanes, spans): Menus) -> Menus {
    (Some(scripts.on_lanes(lanes)), spans)
}

/// Before `drawn` draws a frame of the session of `commands`.
pub(crate) fn before(scripts: &mut ScriptTrack, (ctx, api, commands): (&egui::Context, Option<&Api>, &Commands), drawn: &mut Drawn) {
    let clicked = drawn.marks.clicked_at().or_else(|| drawn.view.cursor());
    scripts.before(Stage { ctx, api, commands }, &mut drawn.timeline, clicked);
}

/// After `drawn` drew its frame at `now`: how it plays goes to the session, and what the person `chose` in a lane's menu is
/// done where it puts a script.
///
/// # Errors
///
/// The view could not move.
pub(crate) fn after(
    scripts: &mut ScriptTrack,
    (ui, api, commands): (&egui::Ui, Option<&Api>, &Commands),
    (drawn, now): (&mut Drawn, Now),
    chose: &mut Option<LaneActionChosen>,
) -> Result<(), String> {
    let clicked = drawn.marks.clicked_at().or_else(|| drawn.view.cursor());
    *chose = scripts.chosen(chose.take(), clicked);
    let stage = Stage { ctx: ui.ctx(), api, commands };
    let run = drawn.run(now);
    let played = scripts.follow_play(stage, &mut drawn.view, run);
    played.and(scripts.after(ui, stage, (&mut drawn.view, drawn.lanes_area)))
}
