//! The labels along the axes, and the room they take.

use super::read::Scene;
use super::words;
use egui::{Rect, Ui, pos2, vec2};
use eventfull_dataset_view::{Across, PlotAxis, Side};
use ve_theme::Tokens;

/// The least room beside the area, in points: an axis without labels still takes a column that is dropped.
const LEAST: f32 = 24.0;
/// The most of the plot's width the labels of one side take.
const SHARE_MAX: f32 = 0.3;

/// The room the labels take at the left and at the right of the area.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Gutters {
    pub(super) left: f32,
    pub(super) right: f32,
}

impl Default for Gutters {
    fn default() -> Self {
        Self { left: LEAST * 2.0, right: LEAST }
    }
}

/// How high the labels under the area are.
pub(super) fn height(tokens: &Tokens) -> f32 {
    tokens.type_scale.small.line_height + 2.0 * tokens.space.xs
}

/// Draws the labels of `scene` in `room` around `area`, those that would lie on another left out. Gives the room those at
/// the sides need.
pub(super) fn draw(ui: &Ui, tokens: &Tokens, room: Rect, area: Rect, scene: &Scene) -> Gutters {
    let most = room.width() * SHARE_MAX;
    let needs = |width: f32| (width + 2.0 * tokens.space.xs).max(LEAST).min(most.max(LEAST));
    across(ui, tokens, (room, area), &scene.plot.bottom, scene.spec.across == Across::Rows);
    let holds = |side: Side| scene.spec.curves.iter().any(|curve| curve.side == side);
    let left = if holds(Side::Left) {
        beside(ui, tokens, area, &scene.plot.left, Side::Left)
    } else {
        0.0
    };
    let right = scene.plot.right.as_ref().map_or(0.0, |axis| beside(ui, tokens, area, axis, Side::Right));
    Gutters { left: needs(left), right: needs(right) }
}

/// The labels at one side, and how wide the widest is.
fn beside(ui: &Ui, tokens: &Tokens, area: Rect, axis: &PlotAxis, side: Side) -> f32 {
    let (font, ink) = (tokens.type_scale.small.font_id(), tokens.colors.text_muted);
    let mut widest = 0.0_f32;
    let mut free = f32::NEG_INFINITY;
    // from the top: the unit stands at the highest number, which is never left out
    for tick in axis.ticks.iter().rev().filter(|tick| (0.0..=axis.values.len_px).contains(&tick.at)) {
        let label = ui.painter().layout_no_wrap(words::tick(&tick.text), font.clone(), ink);
        let size = label.size();
        // a tick of a standing axis is told from the top
        let top = area.top() + tick.at as f32 - size.y / 2.0;
        if top < free {
            continue;
        }
        free = top + size.y;
        widest = widest.max(size.x);
        let x = match side {
            Side::Left => area.left() - tokens.space.xs - size.x,
            Side::Right => area.right() + tokens.space.xs,
        };
        ui.painter().galley(pos2(x, top), label, ink);
    }
    widest
}

/// The labels under the area, the highest number first, which has the unit; the labels of rows from the left.
fn across(ui: &Ui, tokens: &Tokens, (room, area): (Rect, Rect), axis: &PlotAxis, is_rows: bool) {
    let (font, ink) = (tokens.type_scale.small.font_id(), tokens.colors.text_muted);
    let mut free = room.x_range();
    let shown = axis.ticks.iter().filter(|tick| (0.0..=axis.values.len_px).contains(&tick.at));
    let ordered: Vec<_> = if is_rows { shown.collect() } else { shown.rev().collect() };
    for tick in ordered {
        let label = ui.painter().layout_no_wrap(words::tick(&tick.text), font.clone(), ink);
        let width = label.size().x;
        let left = (area.left() + tick.at as f32 - width / 2.0).min(room.right() - width);
        if left < free.min || left + width > free.max {
            continue;
        }
        if is_rows {
            free.min = left + width + tokens.space.s;
        } else {
            free.max = left - tokens.space.s;
        }
        ui.painter().galley(pos2(left, area.bottom()) + vec2(0.0, tokens.space.xs), label, ink);
    }
}
