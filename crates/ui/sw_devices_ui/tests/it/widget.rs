//! The panel as a widget: listed in the open-widget menu, it takes the session's commands from the context.

use crate::{plug, session_on};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::sync::Arc;
use sw_devices::FakeHub;
use sw_devices_ui::{DEVICES_TITLE, DevicesWidget};
use ve_widget::context::Context;
use ve_widget::{Widget as _, WidgetInfo};

fn shown(cx: Context) -> Harness<'static, DevicesWidget> {
    let mut widget = DevicesWidget::default();
    widget.init(&cx);
    let mut h = Harness::builder()
        .with_size(vec2(760.0, 520.0))
        .build_ui_state(move |ui, widget: &mut DevicesWidget| widget.ui(ui, &cx, egui::Id::new("devices")), widget);
    ve_theme::setup(&h.ctx);
    h.run_steps(4);
    h
}

#[test]
fn the_menu_offers_the_devices_panel() {
    assert!(inventory::iter::<WidgetInfo>().any(|w| w.base_title == DEVICES_TITLE));
}

#[test]
fn the_widget_shows_the_devices_of_the_session_in_its_context() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let h = shown(sw_panels::context(session_on(hub), None));
    h.get_by_label("Found (1)");
}

#[test]
fn without_a_session_the_widget_says_so() {
    let h = shown(Context::new(Box::new(())));
    h.get_by_label("No session: the app gave this panel no command API.");
}
