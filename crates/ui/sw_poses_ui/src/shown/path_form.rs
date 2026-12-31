//! The form of the path (FILE-37): the part, the point on it, and how far back the path goes.

use crate::binding::is_held;
use crate::model::Beside;
use crate::shown::draft::Draft;
use crate::shown::{Near, part_choice};
use egui::{DragValue, Ui};
use sw_api_types::SessionSpan;
use sw_poses::span::{MILLISECOND, SECOND, number_of, span_of};
use sw_poses_api::{PoseLength, PosePoint, TRACE_SPAN, TRACE_SPAN_MAX, TraceBindingOwned};
use ve_theme::{ActionButton, Tip, UiExt as _};
use ww_api::prelude::MaxLen;

/// The farthest a point is typed from the origin of its part, in millimetres.
const FAR: f64 = 1e6;
/// The shortest path.
const SHORTEST: SessionSpan = SessionSpan::new(10 * MILLISECOND.get());

/// The form as it was drawn last.
#[derive(Default)]
pub(crate) struct PathForm {
    draft: Draft<TraceBindingOwned>,
}

impl PathForm {
    pub(crate) fn ui(&mut self, ui: &mut Ui, near: &Near<'_>) -> Option<Beside> {
        let bound = near.set.trace.as_ref();
        let mut part = bound.map(|bound| bound.part.as_str().to_owned());
        let before = part.clone();
        ui.horizontal(|ui| {
            ui.label("Path of");
            part_choice(ui, "robot.path part", near.robot, &mut part);
        });
        if part != before {
            let part = MaxLen::new(part?).ok()?;
            let origin = PoseLength::bounded(0.0);
            let new = bound.cloned().map_or_else(
                || TraceBindingOwned {
                    part: part.clone(),
                    point: PosePoint { x: origin, y: origin, z: origin },
                    span: TRACE_SPAN,
                },
                |bound| TraceBindingOwned { part: part.clone(), ..bound },
            );
            return Some(Beside::Trace(Some(new)));
        }
        let Some(bound) = bound else {
            ui.muted_label("Choose the part whose way through the last seconds is drawn, such as the gripper.");
            return None;
        };
        let now = self.draft.follow(bound);
        let is_settled = point(ui, &mut now.point) & span(ui, now);
        if ui.add(ActionButton::new("Remove path", "Draws no path any more. Undo brings it back.")).clicked() {
            return Some(Beside::Trace(None));
        }
        self.draft.settled(is_settled).map(|trace| Beside::Trace(Some(trace)))
    }
}

/// Where the point is on its part; whether nobody has hold of a number.
fn point(ui: &mut Ui, point: &mut PosePoint) -> bool {
    let mut is_settled = true;
    ui.horizontal_wrapped(|ui| {
        ui.label("Point");
        for (name, at) in [("x", &mut point.x), ("y", &mut point.y), ("z", &mut point.z)] {
            let mut millimetres = at.get() * 1_000.0;
            let label = ui.label(name);
            let field = DragValue::new(&mut millimetres).speed(1.0).range(-FAR..=FAR).max_decimals(3).suffix(" mm");
            let about = "How far the point is from the origin of its part, along this axis of the part";
            let field = Tip::new(name).text(about).show(ui.add(field)).labelled_by(label.id);
            is_settled &= !is_held(&field);
            if field.changed() {
                *at = PoseLength::bounded(millimetres / 1_000.0);
            }
        }
    });
    is_settled
}

/// How far back the path goes; whether nobody has hold of the number.
fn span(ui: &mut Ui, trace: &mut TraceBindingOwned) -> bool {
    let mut is_settled = true;
    ui.horizontal(|ui| {
        let label = ui.label("Goes back");
        let ends = number_of(SHORTEST, SECOND)..=number_of(TRACE_SPAN_MAX, SECOND);
        let field = DragValue::from_get_set(|typed| {
            if let Some(span) = typed.and_then(|typed| span_of(typed, SECOND)) {
                trace.span = span;
            }
            number_of(trace.span, SECOND)
        });
        let field = field.speed(0.1).range(ends).max_decimals(3).suffix(" s");
        let about = "How long before the playhead the path begins, at most an hour";
        let field = Tip::new("Goes back").text(about).show(ui.add(field)).labelled_by(label.id);
        is_settled = !is_held(&field);
    });
    is_settled
}
