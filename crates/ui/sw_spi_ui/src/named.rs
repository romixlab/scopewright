//! The names of the panel's controls, for screen readers and tests.

use egui::{Response, Role, WidgetInfo};

/// Names the control `response`, a `kind`: "Bytes to send".
pub(crate) fn name(response: &Response, kind: Role, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, response.enabled(), name));
}
