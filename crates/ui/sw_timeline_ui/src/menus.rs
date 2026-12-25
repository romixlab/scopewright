//! What the person chose in a lane's menu, in the selection's or on an unsaved result, run after the timeline drew.

use crate::drawn::Chosen;
#[cfg(not(target_arch = "wasm32"))]
use crate::{FOLLOW_REPAINT, analyse::Analyses, ask, drawn::Drawn, exporting, lane_entries, toasts};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use sw_commands::Commands;
#[cfg(not(target_arch = "wasm32"))]
use sw_panels::Api;

/// Takes the answers of `analyses` and runs what was `chosen` in `drawn`: an entry in a lane's menu or the selection's,
/// a discard of an unsaved result. An export opens in `exports`, which asks `api`. Without analyses the menus have no entries.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn run(
    (analyses, exports, api): (Option<&mut Analyses>, &mut exporting::Windows, Option<&Api>),
    (ctx, commands): (&egui::Context, &Commands),
    chosen: &Chosen,
    drawn: &Drawn,
) {
    if let Some(analyses) = analyses {
        act((analyses, &mut *exports), (ctx, commands), chosen, drawn);
    }
    if let Some(api) = api {
        exports.show(ctx, api);
    }
}

/// Does what was `chosen`, as [run] says.
#[cfg(not(target_arch = "wasm32"))]
fn act(
    (analyses, exports): (&mut Analyses, &mut exporting::Windows),
    (ctx, commands): (&egui::Context, &Commands),
    chosen: &Chosen,
    drawn: &Drawn,
) {
    let store = drawn.captures.store();
    analyses.poll(ctx);
    toasts::show(ctx);
    if let Some(entry) = chosen.0.as_ref().filter(|entry| exporting::is_chosen(entry)) {
        let selected = drawn.view.selection().range();
        match exporting::of_lane(ctx, &drawn.captures, (entry, selected)) {
            Some(request) => exports.open(request),
            None => sw_panels::notice::raise(ctx, "Not exported", "The lane holds no recording yet"),
        }
    } else if let Some(entry) = &chosen.0
        && !lane_entries::chosen_again(ctx, commands, entry)
    {
        match ask::chosen_on_lane(commands, entry) {
            Some(asked) => ask::tell(ctx, asked),
            None => analyses.choose(entry, store),
        }
    }
    if let Some(unsaved) = &chosen.1 {
        analyses.unsaved(unsaved);
    }
    if let Some((id, range)) = &chosen.2 {
        match ask::chosen(commands, (id, *range), &drawn.timeline) {
            Some(asked) => ask::tell(ctx, asked),
            None => analyses.analyse_span(id, *range, store),
        }
    }
    // The store says nothing to the panel while a spectrogram grows.
    if analyses.computing() {
        ctx.request_repaint_after(Duration::from_millis(FOLLOW_REPAINT.get()));
    }
}

/// The web build puts no entries in the menus: nothing of them is `chosen`.
#[cfg(target_arch = "wasm32")]
pub(crate) fn none(chosen: &Chosen) {
    debug_assert!(chosen.0.is_none(), "the web build puts no entries in a lane's menu");
    debug_assert!(chosen.2.is_none(), "the web build puts no entries in the selection's menu");
}
