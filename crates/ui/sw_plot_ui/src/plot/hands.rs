//! What a pointer does over a plot beside what its chart does itself: a column dropped on an axis.

use super::edit::{AxisName, Change};
use super::menu;
use egui::{Id, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo};
use eventfull_dataset::Columns;
use eventfull_dataset_view::{Across, PlotSpec};
use sw_api::sw_api_types::DataRefOwned;
use sw_fields_ui::{self as field, DraggedField};
use ve_theme::{Tip, Tokens};

/// The rooms of the axes, which take a column.
pub(super) struct Strips([(AxisName, Response); 3]);

impl Strips {
    /// The axes of the plot `id` in what `room` has around `area`. They lie over the chart and leave it its drags.
    pub(super) fn new(ui: &Ui, id: Id, room: Rect, area: Rect) -> Self {
        Self(AxisName::ALL.map(|axis| {
            let rect = match axis {
                AxisName::Left => Rect::from_x_y_ranges(room.left()..=area.left(), area.y_range()),
                AxisName::Right => Rect::from_x_y_ranges(area.right()..=room.right(), area.y_range()),
                AxisName::Bottom => Rect::from_x_y_ranges(area.x_range(), area.bottom()..=room.bottom()),
            };
            let strip = ui.interact(rect, id.with(axis.title()), Sense::hover());
            strip.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, axis.title()));
            let does = "Drag to stretch it, turn the wheel to zoom, double-click to fit. A column's head can be dropped here.";
            (axis, Tip::new(axis.title()).text(does).show(strip))
        }))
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
        let dragged = field::dragged(ui.ctx())?;
        let tokens = Tokens::of_ui(ui);
        let name = sw_panels::shown_name(&dragged.name);
        let Some((table, column)) = dragged.column() else {
            return Some(format!("{name} is of a track: it goes on the timeline or on an axis of an XY view."));
        };
        let mut over = None;
        let mut takes_any = false;
        for (axis, strip) in &self.0 {
            let refused = if table == at {
                menu::refusal(spec, columns, *axis, column)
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
            if strip.dnd_release_payload::<DraggedField>().is_some() {
                changes.push(match axis.side() {
                    None => Change::Across(Across::Column(column.to_owned())),
                    Some(side) => Change::Stand(column.to_owned(), side),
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
