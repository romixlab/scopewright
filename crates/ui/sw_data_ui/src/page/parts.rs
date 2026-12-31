//! Where the parts of the page stand, and the lines between them.

use egui::{Rect, Stroke, Ui, pos2};

/// The width of the list beside the middle.
const LIST_POINTS: f32 = 264.0;
/// The width of the Inspector's place.
const INSPECTOR_POINTS: f32 = 284.0;
/// The least width of the middle; a narrower page gives it up, since the tiles beside the page are the middle then.
const MIDDLE_POINTS_MIN: f32 = 300.0;
/// The share of a narrow page's height that the list takes.
const NARROW_LIST_SHARE: f32 = 0.6;

/// Where the parts of the page stand.
pub(super) struct Parts {
    pub(super) list: Rect,
    /// `None` where the page is too narrow for it.
    pub(super) middle: Option<Rect>,
    pub(super) inspector: Rect,
}

impl Parts {
    /// The parts of `area`, which the bar is over. It says nothing of what they hold, so nothing moves as entries come.
    pub(super) fn of(area: Rect) -> Self {
        let from = pos2(area.left() + LIST_POINTS, area.top());
        if area.width() < LIST_POINTS + MIDDLE_POINTS_MIN {
            let split = area.top() + area.height() * NARROW_LIST_SHARE;
            return Self {
                list: area.with_max_y(split),
                middle: None,
                inspector: area.with_min_y(split),
            };
        }
        let list = area.with_max_x(from.x);
        if area.width() < LIST_POINTS + MIDDLE_POINTS_MIN + INSPECTOR_POINTS {
            let split = area.top() + area.height() * NARROW_LIST_SHARE;
            let right = area.with_min_x(from.x);
            return Self {
                list,
                middle: Some(right.with_max_y(split)),
                inspector: right.with_min_y(split),
            };
        }
        let to = area.right() - INSPECTOR_POINTS;
        Self {
            list,
            middle: Some(Rect::from_min_max(from, pos2(to, area.bottom()))),
            inspector: area.with_min_x(to),
        }
    }
}

/// The lines between the parts.
pub(super) fn lines(ui: &Ui, area: Rect, parts: &Parts) {
    let tokens = ve_theme::Tokens::of_ui(ui);
    let line = Stroke::new(tokens.stroke.thin, tokens.colors.line);
    ui.painter().hline(area.x_range(), area.top(), line);
    if parts.middle.is_some() {
        ui.painter().vline(parts.list.right(), area.y_range(), line);
    }
    if parts.inspector.top() > area.top() {
        ui.painter().hline(parts.inspector.x_range(), parts.inspector.top(), line);
    } else {
        ui.painter().vline(parts.inspector.left(), area.y_range(), line);
    }
}
