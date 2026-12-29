//! The panel as a widget: listed in the open-widget menu, it takes the session's commands from the context.

use crate::{plug, session_on};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::sync::Arc;
use sw_commands::Commands;
use sw_devices::FakeHub;
use sw_devices_ui::{DEVICES_TITLE, DevicesWidget};
use ve_basics::calls::im_promise::{Manual, Runtime, Settings as PromiseSettings, Wake};
use ve_widget::context::Context;
use ve_widget::{Widget as _, WidgetInfo};

/// The widget over `commands`, whose calls run on a manual runtime settled at the start of each frame.
fn shown(commands: Commands) -> Harness<'static, DevicesWidget> {
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    shown_in(sw_panels::context(commands, runtime, (egui::Context::default(), None)), manual)
}

/// The widget in the widgets' context `cx`, `manual` settled at the start of each frame.
fn shown_in(cx: Context, manual: Manual) -> Harness<'static, DevicesWidget> {
    let mut widget = DevicesWidget::default();
    widget.init(&cx);
    let ui = move |widget: &mut DevicesWidget, ui: &mut egui::Ui| widget.ui(ui, &cx, egui::Id::unique("devices"));
    let mut h = sw_ui_testkit::settled(vec2(760.0, 520.0), manual, ui, widget);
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
    let h = shown(session_on(hub));
    h.get_by_label("Found (1)");
}

#[test]
fn without_a_session_the_widget_says_so() {
    let (_, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let h = shown_in(Context::new(Box::new(())), manual);
    h.get_by_label("No session: the app gave this panel no command API.");
}
