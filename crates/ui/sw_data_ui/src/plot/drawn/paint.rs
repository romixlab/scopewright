//! Draws what is drawn on a plot: the shades under the curves, the handles over them. Nothing else here paints, and
//! nothing here decides.

use super::item::Kind;
use super::place::{self, Handle, KNOB, Part, RAIL, Shade};
use super::state::Drawing;
use egui::{Painter, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use ve_theme::Tokens;

/// The dashes of a middle and of a height that is found by itself: their length and the gap, in points.
const DASH: (f32, f32) = (4.0, 3.0);
/// The strength of a shade, so that the grid shows through.
const SHADE: f32 = 0.6;

/// The ring round what has the keyboard.
pub(super) fn ring(painter: &Painter, rect: Rect, tokens: &Tokens) {
    let stroke = Stroke::new(tokens.stroke.medium, tokens.colors.focus);
    painter.rect_stroke(rect, tokens.radius.s, stroke, StrokeKind::Inside);
}

impl Drawing {
    /// The shades and their lines, for under the curves; `painter` only lays out their words.
    pub(super) fn shades(&self, painter: &Painter, area: Rect, tokens: &Tokens) -> Vec<Shape> {
        let mut shapes = Vec::new();
        let Some(shown) = self.shown.as_ref().filter(|_| self.refusal().is_none()) else {
            return shapes;
        };
        for shade in place::shades(&self.value, &shown.axes) {
            let is_chosen = self.chosen == Some(shade.at);
            shapes.push(fill(area, &shade, is_chosen, tokens));
            lines(&mut shapes, area, &shade, is_chosen, tokens);
            if self.kind() == Kind::Band && shade.height.is_none() {
                by_itself((painter, &mut shapes), area, &shade, is_chosen, tokens);
            }
        }
        shapes
    }

    /// The handles, for over the curves.
    pub(super) fn paint_handles(&self, painter: &Painter, area: Rect, tokens: &Tokens) {
        let Some(shown) = self.shown.as_ref().filter(|_| self.refusal().is_none()) else {
            return;
        };
        let handles = place::handles(&self.value, &shown.axes, self.chosen);
        // the chosen one last: a press takes it before others
        let (chosen, others): (Vec<_>, Vec<_>) = handles.into_iter().partition(|handle| self.chosen == Some(handle.at));
        for handle in others.iter().chain(&chosen) {
            let is_lit = self.lit == Some((handle.at, handle.part));
            let colors = &tokens.colors;
            let ink = if is_lit || self.chosen == Some(handle.at) {
                colors.focus
            } else {
                colors.line_strong
            };
            let ground = if is_lit { colors.hover } else { colors.surface_raised };
            knob(painter, area, handle, (ground, Stroke::new(tokens.stroke.thin, ink)), tokens);
        }
        let has_keyboard = |handle: &&Handle| self.ring == Some((handle.at, handle.part));
        if let Some(handle) = chosen.iter().find(has_keyboard) {
            ring(painter, handle.rect.translate(area.min.to_vec2()).expand(tokens.stroke.medium), tokens);
        }
    }
}

/// The ground of an item: over the whole height, or up to the height of a band.
fn fill(area: Rect, shade: &Shade, is_chosen: bool, tokens: &Tokens) -> Shape {
    let top = area.top() + shade.height.unwrap_or(0.0);
    let x = area.left() + shade.left..=area.left() + shade.right;
    let ground = if is_chosen { tokens.colors.selection } else { tokens.colors.wash };
    Shape::rect_filled(Rect::from_x_y_ranges(x, top..=area.bottom()), 0.0, ground.gamma_multiply(SHADE))
}

/// The edges, the place or the middle, and the height.
fn lines(shapes: &mut Vec<Shape>, area: Rect, shade: &Shade, is_chosen: bool, tokens: &Tokens) {
    let ink = if is_chosen {
        tokens.colors.focus
    } else {
        tokens.colors.line_strong
    };
    let stroke = Stroke::new(tokens.stroke.medium, ink);
    let is_place = shade.left == shade.right;
    for x in shade.lines.into_iter().flatten() {
        shapes.push(Shape::vline(area.left() + x, area.y_range(), stroke));
    }
    if let Some(x) = shade.middle.filter(|_| !is_place) {
        let x = area.left() + x;
        let ends = [pos2(x, area.top()), pos2(x, area.bottom())];
        shapes.extend(Shape::dashed_line(&ends, stroke, DASH.0, DASH.1));
    }
    if let Some(y) = shade.height {
        shapes.push(Shape::hline(area.left() + shade.left..=area.left() + shade.right, area.top() + y, stroke));
    }
}

/// That the height of a band is found by itself: a dashed line under the handles, with words where it is chosen.
fn by_itself((painter, shapes): (&Painter, &mut Vec<Shape>), area: Rect, shade: &Shade, is_chosen: bool, tokens: &Tokens) {
    let y = area.top() + RAIL + KNOB;
    let from = pos2(area.left() + shade.left, y);
    let ends = [from, pos2(area.left() + shade.right, y)];
    let stroke = Stroke::new(tokens.stroke.thin, tokens.colors.text_muted);
    shapes.extend(Shape::dashed_line(&ends, stroke, DASH.0, DASH.1));
    if is_chosen {
        let font = tokens.type_scale.small.font_id();
        let below = from + vec2(tokens.space.xs, tokens.space.xs);
        let words = painter.layout_no_wrap("height found by itself".to_owned(), font, tokens.colors.text_muted);
        shapes.push(Shape::galley(below, words, tokens.colors.text_muted));
    }
}

/// A handle: a bar for all of an item, a tab for an edge, a dot for a height.
fn knob(painter: &Painter, area: Rect, handle: &Handle, (ground, stroke): (egui::Color32, Stroke), tokens: &Tokens) {
    let rect = handle.rect.translate(area.min.to_vec2());
    if handle.part == Part::Height {
        painter.circle(rect.center(), KNOB / 2.0, ground, stroke);
        return;
    }
    let rect = rect.shrink(tokens.stroke.thin);
    painter.rect(rect, tokens.radius.s, ground, stroke, StrokeKind::Inside);
    if handle.part != Part::Whole {
        painter.vline(rect.center().x, rect.shrink(tokens.space.xs).y_range(), stroke);
    }
}
