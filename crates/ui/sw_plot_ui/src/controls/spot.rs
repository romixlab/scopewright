//! The buttons that lie over a chart at the names of its axes.

use egui::{Align2, Id, Popup, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2, WidgetInfo, pos2, vec2};
use ve_chart::{AxisPart, AxisSide, Scene};
use ve_theme::Tokens;

/// The room of the caret after the name of an axis, in points.
pub(crate) const CARET: f32 = 11.0;
/// The size of the button of an axis whose name the chart does not draw, in points.
pub(crate) const BARE: Vec2 = vec2(20.0, 18.0);

/// Where a chart lies on the screen.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Lies {
    /// Where it begins: its scene counts from there.
    pub(crate) origin: Vec2,
    /// All that it may take.
    pub(crate) room: Rect,
    /// Where its marks lie, between the axes.
    pub(crate) area: Rect,
}

/// What is painted in a button beside the name that the chart drew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sign {
    /// A caret after the name.
    Caret,
    /// The offer of an axis, in words.
    Offer(&'static str),
    /// A plus, where an axis has no curve and no name.
    Plus,
}

/// Where `scene` drew the name of the axis `part`, and whether that is only the room for one; `None` where it did not.
pub(crate) fn named(scene: &Scene, lies: &Lies, part: AxisPart) -> Option<(Rect, bool)> {
    let place = scene.axes().iter().find(|place| place.pane == 0 && place.of == part)?;
    let name = place.name?;
    let rect = Rect::from_min_max(name.min.into(), name.max.into()).translate(lies.origin);
    rect.is_positive().then_some((rect, place.is_free))
}

/// The place of the button of the axis at `side` where the chart drew no name: beside the area, within the room.
pub(crate) fn bare(lies: &Lies, side: AxisSide) -> Rect {
    let (room, area) = (lies.room, lies.area);
    let min = match side {
        AxisSide::Right => pos2(area.right(), area.top()),
        AxisSide::Across => pos2(area.right() - BARE.x, area.bottom()),
        _ => pos2(area.left() - BARE.x, area.top()),
    };
    let most = room.max - BARE;
    Rect::from_min_size(pos2(min.x.min(most.x).max(room.left()), min.y.min(most.y).max(room.top())), BARE)
}

/// The button `name` at `rect` over a chart, with its `sign`. The one who draws it opens its menu.
pub(crate) fn button(ui: &Ui, (id, rect): (Id, Rect), sign: Sign, name: &str) -> Response {
    let button = ui.interact(rect, id, Sense::click());
    button.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    let tokens = Tokens::of_ui(ui);
    let painter = ui.painter();
    let is_open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&button));
    let is_lit = button.hovered() || is_open;
    if is_lit {
        painter.rect_filled(rect, tokens.radius.s, tokens.colors.wash);
    }
    if ve_theme::shows_focus(&button) {
        let ring = Stroke::new(tokens.stroke.medium, tokens.colors.accent);
        painter.rect_stroke(rect, tokens.radius.s, ring, StrokeKind::Inside);
    }
    let ink = if is_lit { tokens.colors.text } else { tokens.colors.text_muted };
    let font = TextStyle::Button.resolve(ui.style());
    match sign {
        Sign::Offer(text) => {
            painter.text(rect.left_center(), Align2::LEFT_CENTER, text, font, ink);
        }
        Sign::Plus => {
            painter.text(rect.center(), Align2::CENTER_CENTER, "+", font, ink);
        }
        Sign::Caret => {
            let centre = pos2(rect.right() - CARET / 2.0, rect.center().y);
            let points = [vec2(-2.5, -1.25), vec2(0.0, 1.25), vec2(2.5, -1.25)].map(|by| centre + by);
            painter.add(Shape::line(points.to_vec(), Stroke::new(tokens.stroke.medium, ink)));
        }
    }
    button
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDES: [AxisSide; 3] = [AxisSide::Up, AxisSide::Right, AxisSide::Across];
    const LIES: Lies = Lies {
        origin: Vec2::ZERO,
        room: Rect { min: pos2(0.0, 0.0), max: pos2(400.0, 300.0) },
        area: Rect { min: pos2(24.0, 10.0), max: pos2(376.0, 270.0) },
    };

    #[test]
    fn an_axis_without_a_name_has_its_button_beside_the_area() {
        for side in SIDES {
            let rect = bare(&LIES, side);
            assert!(LIES.room.contains_rect(rect), "{side:?} lies in the room");
            assert!(!LIES.area.shrink(1.0).intersects(rect), "{side:?} covers no curve");
        }
    }

    #[test]
    fn a_button_stays_in_a_room_that_ends_at_the_area() {
        let lies = Lies { room: LIES.area, ..LIES };
        for side in SIDES {
            assert!(lies.room.contains_rect(bare(&lies, side)), "{side:?}");
        }
    }
}
