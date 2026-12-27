//! The names of the tile's controls, for screen readers and tests.

use egui::{Response, WidgetInfo, WidgetType};

/// Names the control `response`, a `kind`, `name`: "Remove saved 1".
pub(crate) fn name(response: &Response, kind: WidgetType, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, response.enabled(), name));
}
