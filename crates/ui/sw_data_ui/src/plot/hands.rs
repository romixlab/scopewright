//! What a pointer does over a plot: zoom, pan, the box, and a column dropped on an axis.

use super::edit::{AxisName, Change};
use super::menu;
use super::read::Scene;
use crate::open::DraggedColumn;
use egui::{CursorIcon, DragAndDrop, Key, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType};
use eventfull_dataset::Columns;
use eventfull_dataset_view::{Across, Area, Place, PlotAxis, PlotSpec, ValueAxis, ValueRange};
use eventfull_timeline::input::{ChartTurn, StripTurn};
use sw_api::sw_api_types::DataRefOwned;
use ve_theme::{Tip, Tokens};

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

/// What `axis` shows once it is zoomed in by `zoom` about `about` and moved by `by`, both in points from its low end;
/// `None` where that is what it shows, or no range at all.
fn turned(axis: ValueAxis, (about, zoom, by): (f64, f64, f64)) -> Option<ValueRange> {
    if zoom == 1.0 && by == 0.0 {
        return None;
    }
    let zoomed = axis.scaled(about, 1.0 / zoom)?;
    ValueAxis::new(axis.scale, zoomed, axis.len_px)?.moved(by)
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
                let range = values.scaled(values.len_px / 2.0, f64::from((along / DRAG_PER_E).exp()));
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
                let range = axis_shown.values.moved(f64::from(by));
                changes.extend(range.map(|range| Change::Range(*axis, Some(range))));
            }
        }
    }

    /// What the wheel does, as the preset of the timeline says: in the area it zooms and moves what lies across; over an
    /// axis it zooms that one, as over a time ruler. An axis at a side that has a range of its own moves with a plain turn;
    /// without one that turn is left to the page around the plot.
    fn wheel(&self, ui: &Ui, scene: &Scene, changes: &mut Vec<Change>) {
        let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
        let area = self.area.rect;
        let id = self.area.id.with("wheel");
        let mut turn = |axis: AxisName, (about, zoom, by): (f32, f64, f32)| {
            let shown = axis_of(scene, axis).map(|axis| axis.values);
            let range = shown.and_then(|values| turned(values, (f64::from(about), zoom, f64::from(by))));
            changes.extend(range.map(|range| Change::Range(axis, Some(range))));
        };
        if let Some((axis, _)) = self.axes.iter().find(|(_, strip)| strip.contains_pointer()) {
            let StripTurn { time_px, zoom } = StripTurn::take(ui, id);
            let about = match axis {
                AxisName::Bottom => at.x - area.left(),
                AxisName::Left | AxisName::Right => area.bottom() - at.y,
            };
            turn(*axis, (about, zoom, time_px));
        } else if self.area.contains_pointer() {
            let sides = [AxisName::Left, AxisName::Right].map(|axis| (axis, axis.look(&scene.spec).range.is_some()));
            let ChartTurn { across_px, down_px, zoom } = ChartTurn::take(ui, id, sides.iter().any(|(_, moves)| *moves));
            turn(AxisName::Bottom, (at.x - area.left(), zoom, across_px));
            for (axis, _) in sides.into_iter().filter(|(_, moves)| *moves) {
                turn(axis, (0.0, 1.0, -down_px));
            }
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
