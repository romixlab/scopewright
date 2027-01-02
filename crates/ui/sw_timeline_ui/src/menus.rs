//! What the person chose in a lane's menu, in the selection's or on an unsaved result, run after the timeline drew.

use crate::drawn::Chosen;
#[cfg(not(target_arch = "wasm32"))]
use crate::drawn::{Drawn, Now};
#[cfg(not(target_arch = "wasm32"))]
use crate::{
    FOLLOW_REPAINT, analyse::Analyses, ask, calling, copy_link, exporting, head::Heads, lane_asks, lane_entries, lanes_picture::Lanes,
    toasts,
};
#[cfg(not(target_arch = "wasm32"))]
use eventfull_timeline::widget::LaneActionChosen;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use sw_capture::TickSpan;
#[cfg(not(target_arch = "wasm32"))]
use sw_commands::Commands;
#[cfg(not(target_arch = "wasm32"))]
use sw_export_ui::ExportWindows;
#[cfg(not(target_arch = "wasm32"))]
use sw_panels::{Api, Home};

/// The session a frame drew: its commands, what the heads of its lanes say and when it was.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type Session<'a> = (&'a Commands, &'a Heads, Now);

/// Takes the answers of `analyses` and runs what was `chosen` in `drawn`: an entry in a lane's menu or the selection's,
/// a discard of an unsaved result. An export opens in `exports`, which asks `api`, in the window `home`. Without analyses the menus have no entries.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn run(
    (analyses, exports, api): (Option<&mut Analyses>, &mut ExportWindows, Option<(&Api, &Home)>),
    (ui, session): (&egui::Ui, Session<'_>),
    chosen: &Chosen,
    drawn: &Drawn,
) {
    if let Some(analyses) = analyses {
        act((analyses, &mut *exports), (ui, session), chosen, drawn);
    }
    if let Some(api) = api {
        exports.show(ui.ctx(), api);
    }
}

/// Does what was `chosen`, as [run] says.
#[cfg(not(target_arch = "wasm32"))]
fn act((analyses, exports): (&mut Analyses, &mut ExportWindows), (ui, session): (&egui::Ui, Session<'_>), chosen: &Chosen, drawn: &Drawn) {
    let (ctx, (commands, heads, _)) = (ui.ctx(), session);
    let store = drawn.captures.store();
    analyses.open_menu.follow(ui, &drawn.timeline);
    analyses.poll(ctx);
    toasts::show(ctx);
    let over_span = chosen.2.as_ref().map(|(id, _)| id.as_str());
    if let Some(entry) = &exporting::chosen(chosen.0.as_ref(), over_span) {
        match Lanes::of(ctx, session, (drawn, entry.track)) {
            Ok(lanes) => {
                let picture = lanes.request(ui.max_rect().size());
                exports.open(exporting::of_lane(commands, (&drawn.captures, &drawn.view), (entry, picture)), Box::new(lanes));
            }
            Err(error) => sw_panels::notice::raise(ctx, "Not exported", error),
        }
    } else if let Some(entry) = &chosen.0
        && !took_on_lane(ctx, commands, entry)
    {
        match lane_asks::chosen_on_lane(commands, entry) {
            Some(asked) => ask::tell(ctx, asked),
            None => {
                if entry.id == crate::large::FIND {
                    // the view this entry opens takes it in its first frame
                    crate::find_asked::ask(ctx, commands.focused(), entry.track.track);
                }
                analyses.choose(entry, (commands, heads, store));
            }
        }
    }
    analyses.ask_scale(ctx);
    if let Some(unsaved) = &chosen.1 {
        analyses.unsaved(unsaved);
    }
    if let Some((id, range)) = chosen.2.as_ref().filter(|(id, range)| !is_elsewhere(ctx, commands, (id, *range))) {
        analyses.choose_span(commands, (id, *range), store);
    }
    // The store says nothing to the panel while a spectrogram grows.
    if analyses.computing() {
        ctx.request_repaint_after(Duration::from_millis(FOLLOW_REPAINT.get()));
    }
}

/// Runs the entry `chosen` in a lane's menu where another part than the analyses has it; whether one does.
#[cfg(not(target_arch = "wasm32"))]
fn took_on_lane(ctx: &egui::Context, commands: &Commands, chosen: &LaneActionChosen) -> bool {
    lane_entries::chosen_again(ctx, commands, chosen)
        || copy_link::chosen_on_lane(ctx, commands, chosen)
        || calling::chosen_on_lane(ctx, commands, chosen)
}

/// Whether the entry `id` chosen over a span is of another part than the analyses: an export, or a call, which is handed on.
#[cfg(not(target_arch = "wasm32"))]
fn is_elsewhere(ctx: &egui::Context, commands: &Commands, (id, range): (&str, TickSpan)) -> bool {
    sw_module_menus::span_export(id).is_some() || calling::chosen_over_span(ctx, commands, (id, range))
}

/// The web build puts no entries in the menus: nothing of them is `chosen`.
#[cfg(target_arch = "wasm32")]
pub(crate) fn none(chosen: &Chosen) {
    debug_assert!(chosen.0.is_none(), "the web build puts no entries in a lane's menu");
    debug_assert!(chosen.2.is_none(), "the web build puts no entries in the selection's menu");
}
