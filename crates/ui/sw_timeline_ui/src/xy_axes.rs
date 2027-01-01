//! The axes of an XY view that a person or an agent put fields on (TL-383): which show one, how it goes back to its channel, and
//! where a field that is dragged is dropped.

use egui::{Rect, Ui};
use std::borrow::Cow;
use sw_api::sw_session_api::XyAxis;
use sw_api_types::{SessionId, TrackPair};
use sw_capture::Captures;
use sw_commands::Commands;
use sw_field_views_ui::{Shows, label, on_axes};
use sw_fields_ui::{self as field, ON_AXES, Put, Puts, offer};
use sw_panels::Api;
use ve_theme::ActionButton;

/// The part of the view along its left and its lower edge that takes a field for the axis there.
const AXIS_PART: f32 = 0.25;

/// What the axes of a view show, and the commands of the drops on them.
#[derive(Default)]
pub(crate) struct Axes {
    /// The pair the view is bound to, the one it draws, and what of the project and its lanes [Self::shows] is of.
    of: Option<(TrackPair, TrackPair, u64, u64)>,
    shows: Option<[Shows; 2]>,
    puts: Puts,
}

/// The part of `view` along `axis`, where a field for it is dropped; the two do not meet.
fn strip(view: Rect, axis: XyAxis) -> Rect {
    let corner = egui::pos2(view.left() + view.width() * AXIS_PART, view.bottom() - view.height() * AXIS_PART);
    match axis {
        XyAxis::Y => Rect::from_min_max(view.min, egui::pos2(corner.x, corner.y)),
        _ => Rect::from_min_max(egui::pos2(view.left(), corner.y), view.max),
    }
}

impl Axes {
    /// Looks what the axes of a view bound to `bound` show while it draws `pair`. Whether that changed: the path is then of
    /// something else.
    pub(crate) fn look(&mut self, (commands, captures): (&Commands, &Captures), bound: TrackPair, pair: TrackPair) -> bool {
        let of = (bound, pair, captures.store().project().version(), commands.looks_revision());
        if self.of == Some(of) {
            return false;
        }
        self.of = Some(of);
        let shows = on_axes(captures, bound, pair);
        let changed = self.shows.as_ref().is_some_and(|before| *before != shows);
        self.shows = Some(shows);
        changed
    }

    /// What the axes show; the channels of `pair` before the first look.
    pub(crate) fn shows(&self, pair: TrackPair) -> Cow<'_, [Shows; 2]> {
        match &self.shows {
            Some(shows) => Cow::Borrowed(shows),
            None => Cow::Owned([Shows::Channel(pair.x), Shows::Channel(pair.y)]),
        }
    }

    /// Why the data of `pair`, the channels the view was opened with, is not what it shows; `None` where it is.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn no_data(&self, pair: TrackPair) -> Option<&'static str> {
        let is_own = *self.shows(pair) == [Shows::Channel(pair.x), Shows::Channel(pair.y)];
        (!is_own).then_some("An axis shows a field: export the data of its track from the menu of its lane")
    }

    /// Draws a button for each axis with a field, which gives the axis its channel back.
    pub(crate) fn head(&mut self, ui: &mut Ui, api: Option<&Api>, captures: &Captures) {
        self.puts.frame(ui.ctx());
        let (Some((bound, pair, ..)), Some(shows)) = (self.of, &self.shows) else {
            return;
        };
        let own = [Shows::Channel(pair.x), Shows::Channel(pair.y)];
        let put: Vec<_> = [(XyAxis::X, "X"), (XyAxis::Y, "Y")]
            .into_iter()
            .zip(shows.iter().zip(&own))
            .filter(|(_, (shows, own))| shows != own)
            .map(|((axis, name), (shows, own))| (axis, name, label(captures, shows), label(captures, own)))
            .collect();
        if put.is_empty() {
            return;
        }
        let mut cleared = None;
        ui.horizontal_wrapped(|ui| {
            for (axis, name, shown, channel) in &put {
                let about = format!("The {name} axis shows {shown}. A click shows {channel} there again; undo brings the field back.");
                if ui.add(ActionButton::new(&format!("{name}: {shown} ×"), &about)).clicked() {
                    cleared = Some(*axis);
                }
            }
        });
        if let Some(axis) = cleared {
            self.puts.clear_axis(ui.ctx(), api, (bound, axis));
        }
    }

    /// Offers the axes of the view called `name`, drawn in `room`, to a field that is dragged, and lets the menus of fields of
    /// `project` name the view.
    pub(crate) fn drops(&mut self, ui: &Ui, (api, project): (Option<&Api>, SessionId), (room, name): (Option<Rect>, &str)) {
        let (Some(room), Some((bound, ..))) = (room, self.of) else { return };
        field::tell_xy(ui.ctx(), project, (bound, name));
        field::refuse_item(ui, ui.scope_id().with("sw-xy-item"), room);
        let Some(dragged) = field::dragged(ui.ctx()) else { return };
        let takes = dragged.off_axis().map_or(Ok(()), Err);
        for (axis, does) in ON_AXES {
            let id = ui.scope_id().with(("sw-xy-axis", does));
            if let Some(field) = offer(ui, id, strip(room, axis), (does, takes)) {
                self.puts.send(ui.ctx(), api, (field, Put::Axis(bound, axis)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strips_of_the_axes_do_not_meet() {
        let view = Rect::from_min_max(egui::pos2(10.0, 20.0), egui::pos2(410.0, 220.0));
        let (x, y) = (strip(view, XyAxis::X), strip(view, XyAxis::Y));
        assert_eq!((x.left(), x.right(), x.bottom()), (10.0, 410.0, 220.0), "the lower edge");
        assert_eq!((y.left(), y.top(), y.bottom()), (10.0, 20.0, x.top()), "the left edge above it");
    }
}
