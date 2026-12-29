//! Whether plots have fine lines between the numbers of their axes: one choice for every plot, kept with the window.

use egui::{Context, Id, Ui};
use ve_theme::Tip;

fn id() -> Id {
    Id::unique("sw-data-plot-no-fine-lines")
}

/// Whether the fine lines are drawn: they are until a person turns them off.
pub(super) fn is_on(ctx: &Context) -> bool {
    !ctx.data_mut(|data| data.get_persisted::<bool>(id())).unwrap_or(false)
}

/// Draws the fine lines in the plots of `ctx`, or not.
pub(super) fn set(ctx: &Context, is_on: bool) {
    ctx.data_mut(|data| data.insert_persisted(id(), !is_on));
}

/// The button that turns them off and on.
pub(super) fn button(ui: &mut Ui) {
    let is_on = is_on(ui.ctx());
    let button = ui.add(egui::Button::new("Fine lines").selected(is_on));
    let does = "Fine lines between the numbers of the axes. It holds for every plot.";
    if Tip::new("Fine lines").text(does).show(button).clicked() {
        set(ui.ctx(), !is_on);
    }
}
