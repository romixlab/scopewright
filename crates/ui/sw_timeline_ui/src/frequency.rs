//! The one frequency shown everywhere (`sw_linked_ui::frequency`, TL-291) on the spectrogram lanes of the timeline: marked
//! while the pointer is over a spectrum, and said while it is over a lane.

use eventfull_timeline::surface::Body;
use eventfull_timeline::widget::Timeline;
use eventfull_view::Orientation;
use eventfull_view::heatmap::HeatmapLane;
use sw_api::sw_api_types::eventfull_core::TrackKindOwned;
use sw_api_types::TrackId;
use sw_capture::eventfull_store::Store;
use sw_linked_ui::frequency::{On, point, pointed};
use ve_theme::Tokens;

/// The unit a heat map's axis must have to show a frequency.
const HERTZ: &str = "Hz";

/// The ends of the frequency axis of heat map `track` of `store`, in hertz: the low edge of its lowest cell and the high
/// edge of its highest. `None` for a track without one, or whose cells are not evenly spaced.
fn ends_of(store: &Store, track: TrackId) -> Option<[f64; 2]> {
    let run = sw_jobs::series::runs_of(store, track).into_iter().next()?;
    let described = store.described(run).ok()?;
    let TrackKindOwned::Series(grid) = &described.track_by_id(track)?.kind else {
        return None;
    };
    let axis = grid.axes.first()?;
    let ww_tape::AxisCoordsOwned::Regular { origin, step } = axis.coords else {
        return None;
    };
    let worth = axis.scale.to_f64();
    #[expect(clippy::cast_precision_loss, reason = "a frequency for drawing, to an f64's digits")]
    let edge = |cells: f64| (origin as f64 + (cells - 0.5) * step as f64) * worth;
    Some([edge(0.0), edge(f64::from(axis.extent.0))])
}

/// Marks the frequency pointed at elsewhere on the heat-map lanes of `timeline` over `store` that have a frequency axis,
/// time running as `orientation` says, and says which the pointer is at on one of them.
pub(crate) fn on_lanes(ui: &egui::Ui, (timeline, store): (&Timeline, &Store), orientation: Orientation) {
    let on = On::Lanes(ui.scope_id());
    let elsewhere = pointed(ui.ctx(), on);
    let pointer = ui.ctx().pointer_hover_pos().filter(|_| ui.ui_contains_pointer());
    let mut under = None;
    for (track, body, lane) in heat_maps(timeline) {
        if elsewhere.is_none() && !pointer.is_some_and(|at| body.contains(at)) {
            continue;
        }
        let Some([low, high]) = ends_of(store, track) else { continue };
        if let Some(at) = pointer.filter(|at| body.contains(*at)) {
            let share = match orientation {
                Orientation::Horizontal => (at.y - body.top()) / body.height(),
                Orientation::Vertical => (at.x - body.left()) / body.width(),
            };
            under = Some(low + (high - low) * lane.direction.across(f64::from(share), orientation));
        }
        let share = elsewhere.map(|hertz| (hertz - low) / (high - low)).filter(|share| (0.0..=1.0).contains(share));
        if let Some(share) = share {
            mark(ui, body, lane.direction.across(share, orientation), orientation);
        }
    }
    point(ui.ctx(), on, under);
}

/// The heat-map lanes of `timeline` with a frequency axis that are on screen, and where.
fn heat_maps(timeline: &Timeline) -> impl Iterator<Item = (TrackId, egui::Rect, &HeatmapLane)> {
    let groups = timeline.lanes().groups.iter();
    let entries = groups.flat_map(|group| group.pinned.iter().chain(&group.entries));
    let tracks = entries.filter_map(|entry| match entry {
        eventfull_view::lanes::Entry::Track { track, .. } if track.project.is_none() => Some(*track),
        _ => None,
    });
    tracks.filter_map(|track| match timeline.body(track)? {
        Body::Heatmap(lane) if lane.unit == HERTZ => Some((track.track, timeline.lane_rect(track)?, lane)),
        _ => None,
    })
}

/// Draws a line through `body` at `share` of its thickness.
fn mark(ui: &egui::Ui, body: egui::Rect, share: f64, orientation: Orientation) {
    let tokens = Tokens::of_ui(ui);
    let painter = ui.painter().with_clip_rect(body);
    let stroke = egui::Stroke::new(tokens.stroke.thin, tokens.colors.accent);
    #[expect(clippy::cast_possible_truncation, reason = "a share of a lane")]
    let share = share as f32;
    match orientation {
        Orientation::Horizontal => painter.hline(body.x_range(), body.top() + body.height() * share, stroke),
        Orientation::Vertical => painter.vline(body.left() + body.width() * share, body.y_range(), stroke),
    };
}
