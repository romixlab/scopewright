//! Whether plots have fine lines between the numbers of their axes: one choice for every plot, kept with the window.

use egui::{Context, Id};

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
