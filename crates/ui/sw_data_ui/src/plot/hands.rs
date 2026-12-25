//! What a pointer does over a plot: zoom, pan, the box, and a column dropped on an axis.

use super::edit::{AxisName, Change};
use super::menu;
use super::read::Scene;
use super::zoom;
use crate::open::DraggedColumn;
use egui::{CursorIcon, DragAndDrop, Key, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType};
use eventfull_dataset::Columns;
use eventfull_dataset_view::{Across, Area, Place, PlotAxis, PlotSpec};
use sw_api::sw_api_types::DataRefOwned;
use ve_theme::{Tip, Tokens};

/// How far the wheel turns, in points, for a zoom by e.
const WHEEL_PER_E: f32 = 200.0;
/// How far an axis is dragged, in points, for a zoom by e.
const DRAG_PER_E: f32 = 100.0;

/// The parts of the plot a pointer works with.
pub(super) struct Parts {
    pub(super) area: Response,
    axes: [(AxisName, Response); 3],
}

/// A box dragged with Shift.
#[derive(Clone, Copy)]
pub(super) struct Dragged {
    from: Pos2,
    /// Whether its rows are picked beside those that are.
    pub(super) adds: bool,
}

/// A box when it is let go, in the plot's own points.
pub(super) struct Boxed {
    pub(super) area: Area,
    pub(super) adds: bool,
}

/// `at` on the screen, from the upper left of `area`.
pub(super) fn place(area: Rect, at: Pos2) -> Place {
    let from = at - area.min;
    Place { x: f64::from(from.x), y: f64::from(from.y) }
}

fn axis_of(scene: &Scene, axis: AxisName) -> Option<&PlotAxis> {
    match axis {
        AxisName::Bottom => Some(&scene.plot.bottom),
        AxisName::Left => Some(&scene.plot.left),
        AxisName::Right => scene.plot.right.as_ref(),
    }
}

impl Parts {
    /// The parts of the plot named `name`: `area`, and the axes in what `room` has around it.
    pub(super) fn new(ui: &Ui, name: &str, room: Rect, area: Rect) -> Self {
        // two plots side by side may have parents of the same `id`, never of the same `unique_id`
        let id = ui.unique_id().with("plot");
        let response = ui.interact(area, id.with("area"), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, format!("Plot of {name}")));
        let axes = AxisName::ALL.map(|axis| {
            let (rect, cursor) = match axis {
                AxisName::Left => (Rect::from_x_y_ranges(room.left()..=area.left(), area.y_range()), CursorIcon::ResizeVertical),
                AxisName::Right => (Rect::from_x_y_ranges(area.right()..=room.right(), area.y_range()), CursorIcon::ResizeVertical),
                AxisName::Bottom => (Rect::from_x_y_ranges(area.x_range(), area.bottom()..=room.bottom()), CursorIcon::ResizeHorizontal),
            };
            let strip = ui.interact(rect, id.with(axis.title()), Sense::click_and_drag()).on_hover_cursor(cursor);
            strip.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, axis.title()));
            let does = "Drag to stretch it, turn the wheel to zoom, double-click to fit. A column's head can be dropped here.";
            (axis, Tip::new(axis.title()).text(does).show(strip))
        });
        Self { area: response, axes }
    }

    /// The zooms and pans of this frame, as ranges of the axes of `scene`.
    pub(super) fn moves(&self, ui: &Ui, scene: &Scene, is_boxing: bool, changes: &mut Vec<Change>) {
        self.wheel(ui, scene, changes);
        for (axis, strip) in &self.axes {
            let Some(values) = axis_of(scene, *axis).map(|axis| &axis.values) else {
                continue;
            };
            let delta = strip.drag_delta();
            // up and to the right stretches
            let along = if *axis == AxisName::Bottom { -delta.x } else { delta.y };
            if strip.dragged() && along != 0.0 {
                let range = zoom::scaled(values, values.len_px / 2.0, f64::from((along / DRAG_PER_E).exp()));
                changes.extend(range.map(|range| Change::Range(*axis, Some(range))));
            }
            if strip.double_clicked() {
                changes.push(Change::Range(*axis, None));
            }
        }
        if self.area.dragged() && !is_boxing {
            self.pan(scene, self.area.drag_delta(), changes);
        }
        if self.area.double_clicked() {
            changes.push(Change::FitAll);
        }
    }

    /// Moves what is drawn by `delta`.
    fn pan(&self, scene: &Scene, delta: Vec2, changes: &mut Vec<Change>) {
        for (axis, _) in &self.axes {
            let by = if *axis == AxisName::Bottom { -delta.x } else { delta.y };
            if let Some(axis_shown) = axis_of(scene, *axis).filter(|_| by != 0.0) {
                let range = zoom::moved(&axis_shown.values, f64::from(by));
                changes.extend(range.map(|range| Change::Range(*axis, Some(range))));
            }
        }
    }

    /// Zooms every axis about the pointer in the area, one over its own strip. Sideways it pans.
    fn wheel(&self, ui: &Ui, scene: &Scene, changes: &mut Vec<Change>) {
        let in_area = self.area.contains_pointer();
        let is_over = |strip: &Response| in_area || strip.contains_pointer();
        if !self.axes.iter().any(|(_, strip)| is_over(strip)) {
            return;
        }
        let (turned, pinched, at) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.latest_pos()));
        let Some(at) = at.filter(|_| turned != Vec2::ZERO || pinched != 1.0) else {
            return;
        };
        // taken, so that the page around the plot stays where it is
        ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        let share = f64::from((-turned.y / WHEEL_PER_E).exp() / pinched.max(f32::MIN_POSITIVE));
        if share == 1.0 {
            if in_area {
                self.pan(scene, Vec2::new(turned.x, 0.0), changes);
            }
            return;
        }
        for (axis, _) in self.axes.iter().filter(|(_, strip)| is_over(strip)) {
            let about = match axis {
                AxisName::Bottom => at.x - self.area.rect.left(),
                AxisName::Left | AxisName::Right => self.area.rect.bottom() - at.y,
            };
            let range = axis_of(scene, *axis).and_then(|axis| zoom::scaled(&axis.values, f64::from(about), share));
            changes.extend(range.map(|range| Change::Range(*axis, Some(range))));
        }
    }

    /// Goes on with the box in `dragged`; gives it when it is let go. Escape gives it up.
    pub(super) fn boxed(&self, ui: &Ui, dragged: &mut Option<Dragged>) -> Option<Boxed> {
        let (modifiers, origin, at) = ui.input(|i| (i.modifiers, i.pointer.press_origin(), i.pointer.latest_pos()));
        if self.area.drag_started() && modifiers.shift {
            *dragged = origin.map(|from| Dragged { from, adds: modifiers.command });
        }
        if dragged.is_some() && ui.input(|i| i.key_pressed(Key::Escape)) {
            *dragged = None;
        }
        if self.area.dragged() {
            return None;
        }
        let held = dragged.take()?;
        let (from, to) = (place(self.area.rect, held.from), place(self.area.rect, at?));
        self.area.drag_stopped().then_some(Boxed { area: Area { from, to }, adds: held.adds })
    }

    /// The box as it is drawn.
    pub(super) fn box_shown(&self, ui: &Ui, dragged: Option<Dragged>) -> Option<Rect> {
        let at = ui.input(|i| i.pointer.latest_pos())?;
        Some(Rect::from_two_pos(dragged?.from, at).intersect(self.area.rect))
    }

    /// Lights the axes that take the column that is dragged, and takes it where it is dropped. Gives what to say of it;
    /// `None` while none is dragged.
    pub(super) fn dropped(
        &self,
        ui: &Ui,
        (at, columns): (&DataRefOwned, &Columns),
        spec: &PlotSpec,
        changes: &mut Vec<Change>,
    ) -> Option<String> {
        let dragged = DragAndDrop::payload::<DraggedColumn>(ui.ctx())?;
        let tokens = Tokens::of_ui(ui);
        let name = sw_panels::shown_name(&dragged.column);
        let mut over = None;
        let mut takes_any = false;
        for (axis, strip) in &self.axes {
            let refused = if dragged.table == *at {
                menu::refusal(spec, columns, *axis, &dragged.column)
            } else {
                Some("That column is of another table.".to_owned())
            };
            if refused.is_none() {
                takes_any = true;
                let stroke = Stroke::new(tokens.stroke.medium, tokens.colors.accent);
                ui.painter().rect_filled(strip.rect, 0.0, tokens.colors.wash);
                ui.painter().rect_stroke(strip.rect, 0.0, stroke, StrokeKind::Inside);
            }
            if !strip.contains_pointer() {
                continue;
            }
            let title = axis.title().to_lowercase();
            if let Some(why) = refused {
                over = Some(format!("The {title} does not take {name}: {why}"));
                continue;
            }
            over = Some(format!("Let go to put {name} on the {title}."));
            if strip.dnd_release_payload::<DraggedColumn>().is_some() {
                changes.push(match axis.side() {
                    None => Change::Across(Across::Column(dragged.column.clone())),
                    Some(side) => Change::Stand(dragged.column.clone(), side),
                });
            }
        }
        Some(over.unwrap_or_else(|| {
            if takes_any {
                format!("Drop {name} on a lit axis.")
            } else {
                format!("No axis takes {name}. Hold it over one to see why.")
            }
        }))
    }
}
