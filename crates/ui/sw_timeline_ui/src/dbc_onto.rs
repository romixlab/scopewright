//! A DBC file dragged over a lane of CAN frames (CAN-6): the lane says that a drop there names its signals. The app reads the
//! lane under a drop with [`frames_at`] and opens the CAN panel on it, which brings the file into the project.

use egui::{Pos2, Rect};
use sw_api_types::TrackRef;

/// The lane of CAN frames a DBC file hovered at the last frame, kept in egui's memory for [`frames_at`].
#[derive(Clone, Copy)]
struct Shown {
    /// The timeline that shows the lane.
    #[cfg_attr(
        target_arch = "wasm32",
        expect(dead_code, reason = "the browser takes no dropped paths: no lane is shown")
    )]
    timeline: eventfull_timeline::active::TimelineId,
    /// The frames of the lane.
    track: TrackRef,
    /// The lane's body.
    body: Rect,
}

fn shown_id() -> egui::Id {
    egui::Id::unique("sw_timeline_ui::dbc_onto")
}

/// The CAN frames of the lane a DBC file dropped at `pos` was dragged over; `None` over anything else.
pub fn frames_at(ctx: &egui::Context, pos: Pos2) -> Option<TrackRef> {
    let shown = ctx.data(|data| data.get_temp::<Shown>(shown_id()))?;
    shown.body.contains(pos).then_some(shown.track)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use hover::{frame, is_dbc, lane_under};

#[cfg(not(target_arch = "wasm32"))]
mod hover {
    use super::{Shown, shown_id};
    use egui::{Pos2, Rect, Ui};
    use eventfull_timeline::widget::Timeline;
    use std::path::Path;
    use sw_api_types::TrackId;
    use sw_capture::eventfull_store::Store;
    use ve_theme::Tokens;

    /// What the lane says while a DBC file is over it.
    const HINT: &str = "Name the signals of these frames";

    /// Whether `file` is a DBC file by its name.
    pub(crate) fn is_dbc(file: &Path) -> bool {
        file.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("dbc"))
    }

    /// The track whose lane body holds `pos`, and the body.
    pub(crate) fn lane_under(timeline: &Timeline, pos: Pos2) -> Option<(TrackId, Rect)> {
        let groups = timeline.lanes().groups.iter();
        let entries = groups.flat_map(|group| group.pinned.iter().chain(&group.entries));
        let lanes = entries.filter_map(|entry| match entry {
            // A lane of a project kept apart, or pinned to one run, is no track a file joins.
            eventfull_view::lanes::Entry::Track { track, .. } if track.project.is_none() && track.run.is_none() => Some(track.track),
            _ => None,
        });
        lanes
            .filter_map(|track| Some((track, timeline.lane_rect(track)?)))
            .find(|(_, body)| body.contains(pos))
    }

    /// Marks the lane of CAN frames under the pointer of `timeline` over `store` while a DBC file is dragged there, and keeps
    /// it for [`super::frames_at`] at the frame the file is dropped.
    pub(crate) fn frame(ui: &mut Ui, (timeline, store): (&Timeline, &Store)) {
        let (hovers, dropped, pos) = ui.ctx().input(|input| {
            let hovers = input.raw.hovered_files.iter().any(|file| file.path.as_deref().is_some_and(is_dbc));
            (hovers, !input.raw.dropped_files.is_empty(), input.pointer.hover_pos())
        });
        // The drop reads the lane of the frame before: it comes with nothing hovered.
        if dropped {
            return;
        }
        let lane = pos.filter(|_| hovers).and_then(|pos| lane_under(timeline, pos));
        let frames = lane.and_then(|(track, body)| Some((sw_jobs::can::frames_of(store, track)?, body)));
        let Some((track, body)) = frames else {
            // the lane hovered may be another timeline's
            ui.ctx().data_mut(|data| {
                if data.get_temp::<Shown>(shown_id()).is_some_and(|shown| shown.timeline == timeline.id()) {
                    data.remove::<Shown>(shown_id());
                }
            });
            return;
        };
        draw(ui, body);
        let shown = Shown { timeline: timeline.id(), track, body };
        ui.ctx().data_mut(|data| data.insert_temp(shown_id(), shown));
    }

    /// Draws that a drop on `body` names the lane's signals.
    fn draw(ui: &mut Ui, body: Rect) {
        let tokens = Tokens::of_ui(ui);
        let c = &tokens.colors;
        let radius = egui::CornerRadius::same(tokens.radius.m);
        let painter = ui.painter().clone();
        let stroke = (tokens.stroke.thin, c.accent);
        painter.rect(body, radius, c.accent.gamma_multiply(0.12), stroke, egui::StrokeKind::Inside);
        let font = egui::TextStyle::Small.resolve(ui.style());
        painter.text(body.center(), egui::Align2::CENTER_CENTER, HINT, font, c.text);
        let lane = ui.interact(body, ui.scope_id().with("dbc_onto.body"), egui::Sense::hover());
        lane.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Unknown, true, HINT));
        ve_theme::Tip::new(HINT)
            .text("A drop here brings the DBC file into the project and opens the CAN panel on this track, where each signal gets a lane by a tick")
            .show(lane);
    }
}
