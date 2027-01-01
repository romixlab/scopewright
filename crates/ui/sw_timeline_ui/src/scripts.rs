//! The scripts tied to places of the timeline (SCR-13): what the panel gives their part of it, [ScriptTrack], in a frame.

use crate::drawn::{Chosen, Drawn, Menus, Now};
use eventfull_timeline::widget::SelectionActions;
use sw_api_types::{TrackId, TrackRef};
use sw_commands::Commands;
use sw_jobs::series::runs_of;
use sw_linked_ui::linked::session_span;
use sw_panels::Api;
use sw_script_track_ui::{ScriptTrack, Stage};

/// The menus of a lane and of the selection, with the entries that put a script there.
pub(crate) fn on_lanes(scripts: &ScriptTrack, commands: Commands, (lanes, spans): Menus) -> Menus {
    let scripted = scripts.on_span();
    let on_span: SelectionActions = Box::new(move |selection| {
        let mut entries = spans.as_ref().map(|spans| spans(selection)).unwrap_or_default();
        let captures = commands.captures();
        let first = |track: &TrackId| Some(TrackRef { run: *runs_of(captures.store(), *track).first()?, track: *track });
        let tracks: Vec<TrackRef> = selection.tracks().unwrap_or_default().iter().filter_map(first).collect();
        entries.extend(scripted(&commands, selection.range().and_then(session_span), &tracks));
        entries
    });
    (Some(scripts.on_lanes(lanes)), Some(on_span))
}

/// Before `drawn` draws a frame of the session of `commands`.
pub(crate) fn before(scripts: &mut ScriptTrack, (ctx, api, commands): (&egui::Context, Option<&Api>, &Commands), drawn: &mut Drawn) {
    let clicked = drawn.marks.clicked_at().or_else(|| drawn.view.cursor());
    scripts.before(Stage { ctx, api, commands }, &mut drawn.timeline, clicked);
    drawn.waits = scripts.on_heads();
}

/// After `drawn` drew its frame at `now`: a hand of the person on it pauses following (AI-5), how it plays goes to the
/// session, and what the person `chose` in a menu is done where it is one of theirs.
///
/// # Errors
///
/// The view could not move.
pub(crate) fn after(
    scripts: &mut ScriptTrack,
    (ui, api, commands): (&egui::Ui, Option<&Api>, &Commands),
    (drawn, now): (&mut Drawn, Now),
    chose: &mut Chosen,
) -> Result<(), String> {
    let clicked = drawn.marks.clicked_at().or_else(|| drawn.view.cursor());
    chose.0 = scripts.chosen(chose.0.take(), clicked);
    chose.2 = scripts.chosen_on_span(chose.2.take());
    if core::mem::take(&mut scripts.asker.is_put) {
        drawn.lead.hand();
    }
    crate::lead::after(ui, (api, commands), drawn);
    let stage = Stage { ctx: ui.ctx(), api, commands };
    let run = drawn.run(now);
    let played = scripts.follow_play(stage, &mut drawn.view, run);
    played.and(scripts.after(ui, stage, (&mut drawn.view, drawn.lanes_area)))
}
