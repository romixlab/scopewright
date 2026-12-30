//! The window the benchmarks draw the timeline in, without a screen.

use egui::vec2;
use egui_kittest::Harness;
use im_promise::{Runtime, Settings as PromiseSettings, Wake};
use sw_commands::Commands;
use sw_timeline_ui::TimelinePanel;
use ve_widget::Widget as _;
use ve_widget::context::Context;

/// The size of the window.
const SIZE: [f32; 2] = [1_600.0, 900.0];

/// What the window holds.
pub(crate) struct Window {
    panel: TimelinePanel,
    cx: Context,
}

/// A window with the timeline of `commands`, its first frame drawn.
pub(crate) fn window(commands: Commands) -> Harness<'static, Window> {
    let (builder, render_state) = eventfull_headless::gpu_harness();
    let (runtime, calls) = Runtime::manual(Wake::None, PromiseSettings::default());
    let mut shared = Some((commands, runtime, render_state));
    let state = Window { panel: TimelinePanel::default(), cx: Context::new(Box::new(())) };
    let builder = builder.with_context_setup(ve_theme::setup);
    builder.with_size(vec2(SIZE[0], SIZE[1])).with_step_dt(1.0 / 60.0).build_ui_state(
        move |ui, window: &mut Window| {
            if let Some((commands, runtime, render_state)) = shared.take() {
                window.cx = sw_panels::context(commands, runtime, (ui.ctx().clone(), Some(render_state)));
                window.panel.init(&window.cx);
            }
            calls.settle();
            window.panel.logic(&window.cx);
            window.panel.ui(ui, &window.cx, egui::Id::unique("timeline"));
            calls.settle();
        },
        state,
    )
}
