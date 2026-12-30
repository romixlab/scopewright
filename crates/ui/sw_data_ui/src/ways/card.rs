//! The frame of a card over the page.

use egui::{Align2, Area, Context, Frame, Id, Margin, Order, RichText, Stroke, Ui, vec2};
use ve_theme::Tokens;

/// The width of a card.
const WIDTH_POINTS: f32 = 460.0;

/// Draws the card `id`, called `title`, over the lower edge of the window, with `body` in it. What is under it stays in use.
pub(super) fn show<R>(ctx: &Context, id: &'static str, title: String, body: impl FnOnce(&mut Ui) -> R) -> R {
    let tokens = Tokens::of(ctx, ctx.theme());
    let area = Area::new(Id::unique(id))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -2.0 * tokens.space.xl));
    let shown = area.show(ctx, |ui| {
        Frame::new()
            .fill(tokens.colors.surface_raised)
            .stroke(Stroke::new(tokens.stroke.thin, tokens.colors.line_strong))
            .corner_radius(tokens.radius.l)
            .inner_margin(Margin::from(tokens.space.l))
            .show(ui, |ui| {
                ui.set_width(WIDTH_POINTS);
                ui.label(RichText::new(title).font(tokens.type_scale.title.font_id()).color(tokens.colors.title));
                ui.add_space(tokens.space.s);
                body(ui)
            })
            .inner
    });
    shown.inner
}
