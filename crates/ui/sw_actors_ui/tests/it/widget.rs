//! The panel as a widget: listed in the open-widget menu, it takes the session's commands from the context.

use crate::Bench;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_actors_ui::{AGENTS_TITLE, AgentsWidget};
use ve_widget::context::Context;
use ve_widget::{Widget as _, WidgetInfo};

fn shown(cx: Context) -> Harness<'static, AgentsWidget> {
    let mut widget = AgentsWidget::default();
    widget.init(&cx);
    let mut h = Harness::builder()
        .with_size(vec2(760.0, 900.0))
        .build_ui_state(move |ui, widget: &mut AgentsWidget| widget.ui(ui, &cx, egui::Id::new("agents")), widget);
    ve_theme::setup(&h.ctx);
    h.run_steps(4);
    h
}

#[test]
fn the_menu_offers_the_agents_panel() {
    assert!(inventory::iter::<WidgetInfo>().any(|w| w.base_title == AGENTS_TITLE));
}

#[test]
fn the_widget_shows_the_calls_of_the_session_in_its_context() {
    let bench = Bench::new();
    let _call = bench.agent_cycles();
    let h = shown(sw_panels::context(bench.commands.clone(), None));
    h.get_by_label("Waiting for you (1)");
    h.get_by_label("Approve once");
}

#[test]
fn without_a_session_the_widget_says_so() {
    let h = shown(Context::new(Box::new(())));
    h.get_by_label("No session: the app gave this panel no command API.");
}
