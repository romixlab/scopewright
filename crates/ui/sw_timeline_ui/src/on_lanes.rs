//! What the panel puts on the lanes besides their data: the entries of their menus, what their heads hold and their
//! states.

use crate::TimelinePanel;
use crate::drawn::{Drawn, Menus};
use crate::head::Heads;
#[cfg(not(target_arch = "wasm32"))]
use crate::{analyse, copy_link, dbc_onto, exporting, lane_asks, lane_bands, lane_entries, lane_looks, large, sounds};
use crate::{ask, frequency, lane_list};
use eventfull_view::status::LaneState;
use sw_api_types::TrackId;
use sw_capture::eventfull_store::LaneTrack;
use sw_commands::Commands;
use sw_panels::Api;

/// Follows the pointer over the lanes `drawn` just shown: a file, a lane or a field dragged there, the lane the list of lanes
/// lights, and the frequency under it.
pub(crate) fn pointed(ui: &mut egui::Ui, (commands, api): (&Commands, Option<&Api>), drawn: &mut Drawn) {
    #[cfg(not(target_arch = "wasm32"))]
    dbc_onto::frame(ui, (&drawn.timeline, drawn.captures.store()));
    ask::dragged(ui, commands, drawn);
    let orientation = drawn.layout.arrangement.orientation;
    let what = (commands, &**drawn.captures.store(), api);
    drawn.splits.drops(ui, what, &drawn.timeline, (drawn.lanes_area, orientation));
    lane_list::frame(ui, commands.focused(), (&drawn.timeline, drawn.view.leads(), drawn.view.selection().is_empty()));
    frequency::on_lanes(ui, (&drawn.timeline, drawn.captures.store()), orientation);
}

/// Sends what the person changed on the lanes of `drawn` to `api`: the marks, the names of rows and the keep rules.
pub(crate) fn send(ctx: &egui::Context, api: Option<&Api>, drawn: &mut Drawn) {
    drawn.marks.send(ctx, api);
    drawn.rows.send(ctx, api);
    drawn.keep.send(ctx, api);
}

impl TimelinePanel {
    /// The entries the panel puts in a lane's menu and in the selection's (TL-255), over the session's store.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn menus(&self, commands: &Commands) -> Menus {
        let Some(analyses) = &self.analyses else { return (None, None) };
        let spans = analyse::Analyses::span_actions(commands.clone());
        let spans = sw_module_menus::offered_on_selection(commands.clone(), spans, sw_linked_ui::names::lane_name);
        let lanes = exporting::offered_on_lane(lane_asks::offered_on_lane(commands.clone(), analyses.actions(commands.clone())));
        let lanes = sw_module_menus::offered_on_lane(commands.clone(), lanes);
        let lanes = lane_looks::offered_on_lane(commands.clone(), lanes);
        let lanes = lane_bands::offered_on_lane(commands.clone(), lanes);
        let lanes = lane_entries::offered_again(commands.clone(), lanes);
        let lanes = large::offered_on_lane(commands.clone(), lanes);
        let lanes = sounds::offered_on_lane(commands.clone(), lanes);
        let lanes = copy_link::offered_on_lane(commands.clone(), lanes);
        (Some(lanes), Some(spans))
    }

    /// What the heads of the session's result lanes, sound tracks and stuck recordings hold.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn heads(&self, commands: &Commands) -> Heads {
        let waiting = commands.waiting_lanes();
        let Some(analyses) = &self.analyses else {
            return Heads { waiting, ..Heads::default() };
        };
        let heads = analyses.heads(commands.captures().store(), self.wall_zero());
        Heads {
            sounds: self.sounds.heads(commands, &self.playback),
            waiting,
            ..heads
        }
    }

    /// Follows the sound tracks of the project `commands` shows, and leaves out of what plays those the person chose not
    /// to hear (FILE-19).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn follow_sounds(&mut self, commands: &Commands) {
        self.sounds.follow(commands);
        self.playback.leave_out(self.sounds.left_out(commands));
    }

    /// The web build plays no sound, so none is left out.
    #[cfg(target_arch = "wasm32")]
    pub(crate) const fn follow_sounds(&self, _commands: &Commands) {}

    /// The tracks of the heat maps whose lowest bin draws on top (TL-266).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn falling(&self) -> Vec<TrackId> {
        self.analyses.as_ref().map(analyse::Analyses::falling).unwrap_or_default()
    }

    /// The states of the lanes the store does not tell of: a result that failed, and why (TL-315), or computes
    /// (TL-361), and a recording that waits for its device (REC-19) or did not go on with it (TL-4).
    pub(crate) fn lane_states(&self, commands: &Commands) -> Vec<(LaneTrack, LaneState)> {
        let waiting = sw_linked_ui::live::waiting(commands);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(analyses) = &self.analyses {
            let results = analyses.lane_states(commands.captures().store());
            return results.into_iter().chain(waiting).collect();
        }
        waiting.collect()
    }

    /// The web build makes no heat map.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn falling(&self) -> Vec<TrackId> {
        Vec::new()
    }

    /// The web build analyses nothing: its heads hold the stuck recordings alone.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn heads(&self, commands: &Commands) -> Heads {
        Heads { waiting: commands.waiting_lanes(), ..Heads::default() }
    }

    /// The web build puts no entries in a lane's menu or the selection's: it opens no sound file to analyse.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn menus(&self, _commands: &Commands) -> Menus {
        (None, None)
    }
}
