//! The frame of what floats over the window: the tool's menu, the notes and the question of an agent.

use egui::{Frame, Margin, Stroke, Ui};
use ve_theme::{Tokens, Tone};

/// Width of the bar at a panel's left in the tone of what it tells, in points.
const BAR_WIDTH: f32 = 3.0;

/// A raised frame.
pub(crate) fn frame(t: &Tokens) -> Frame {
    Frame::new()
        .fill(t.colors.surface_raised)
        .stroke(Stroke::new(t.stroke.thin, t.colors.line_strong))
        .corner_radius(t.radius.s)
        .inner_margin(Margin::symmetric(t.space.l as i8, t.space.m as i8))
}

/// Draws `add` in a [frame] with a bar in `tone` at its left.
pub(crate) fn toned<R>(ui: &mut Ui, t: &Tokens, tone: Tone, add: impl FnOnce(&mut Ui) -> R) -> R {
    let drawn = frame(t).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = t.space.xs;
        add(ui)
    });
    let mut bar = drawn.response.rect;
    bar.set_width(BAR_WIDTH);
    ui.painter().rect_filled(bar, t.radius.s, tone.color(t));
    drawn.inner
}
