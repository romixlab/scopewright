//! Which lane's menu is open. The timeline asks for the entries of every lane on screen at each frame, and those that name
//! another track (XY with, the operators of two) take a look at every series of the project per lane: only the lane whose
//! menu shows them makes them (TL-283).

use eventfull_timeline::widget::Timeline;
use eventfull_view::lanes::Entry;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::Item;
use sw_capture::eventfull_store::LaneTrack;

/// The lane whose menu is open, shared with the menus the timeline draws.
#[derive(Debug, Clone, Default)]
pub(crate) struct OpenMenu(Arc<Mutex<State>>);

#[derive(Debug, Default)]
struct State {
    /// The track of the lane whose menu the last frame drew open.
    on: Option<LaneTrack>,
    /// How many times a lane listed the other tracks.
    listed: Count<Item, u64>,
}

impl OpenMenu {
    /// Whether the menu of the lane of `track` is open, so that it lists the other tracks; counted where it does.
    pub(crate) fn lists(&self, track: LaneTrack) -> bool {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let is_open = state.on == Some(track);
        if is_open {
            state.listed = state.listed.saturating_add(Count::new(1));
        }
        is_open
    }

    /// How many times a lane listed the other tracks.
    pub(crate) fn listed(&self) -> Count<Item, u64> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).listed
    }

    /// Notes which menu is open after `timeline` drew into `ui`; one that just opened is drawn again with its lists.
    pub(crate) fn follow(&self, ui: &egui::Ui, timeline: &Timeline) {
        let on = open_on(ui, timeline);
        let before = core::mem::replace(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner).on, on);
        if before != on {
            ui.ctx().request_repaint();
        }
    }
}

/// The track of the lane of `timeline`, drawn into `ui`, whose head a menu is open from.
fn open_on(ui: &egui::Ui, timeline: &Timeline) -> Option<LaneTrack> {
    let ctx = ui.ctx();
    if !egui::Popup::is_any_open(ctx) {
        return None;
    }
    let drawn: Vec<(egui::Id, egui::Rect)> =
        ctx.viewport(|viewport| viewport.this_pass.widgets.get_layer(ui.layer_id()).map(|widget| (widget.id, widget.rect)).collect());
    // a menu goes by the widget it opens from
    let is_open = |id: egui::Id| {
        let from = ctx.read_response(id);
        from.is_some_and(|from| egui::Popup::is_id_open(ctx, egui::Popup::default_response_id(&from)))
    };
    let (_, head) = drawn.into_iter().find(|(id, _)| is_open(*id))?;
    let groups = &timeline.lanes().groups;
    let entries = groups.iter().flat_map(|group| group.pinned.iter().chain(&group.entries));
    let mut lanes = entries.filter_map(|entry| match entry {
        Entry::Track { track, .. } => Some(*track),
        _ => None,
    });
    let on = lanes.find(|lane| timeline.head_rect(*lane).is_some_and(|rect| rect.contains(head.center())))?;
    Some(timeline.tracks().track_of(on))
}
