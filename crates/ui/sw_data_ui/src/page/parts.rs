//! Where the parts of the page stand, and the lines between them.

use egui::{Rect, Stroke, Ui, pos2};

/// The width of the list beside the middle.
const LIST_POINTS: f32 = 264.0;
/// The width of the place for the details of the entry picked, at a page without an Inspector beside it.
const DETAILS_POINTS: f32 = 284.0;
/// The least width of the middle; a narrower page gives it up, since the tiles beside the page are the middle then.
const MIDDLE_POINTS_MIN: f32 = 300.0;
/// The share of a narrow page's height that the list takes.
const NARROW_LIST_SHARE: f32 = 0.6;

/// Where the parts of the page stand.
pub(super) struct Parts {
    pub(super) list: Rect,
    /// `None` where the page is too narrow for it.
    pub(super) middle: Option<Rect>,
    /// The place for the details of the entry picked; `None` where the Inspector shows them.
    pub(super) details: Option<Rect>,
}

impl Parts {
    /// The parts of `area`, which the bar is over, in a window without an Inspector. It says nothing of what they hold, so
    /// nothing moves as entries come.
    pub(super) fn of(area: Rect) -> Self {
        let from = pos2(area.left() + LIST_POINTS, area.top());
        if area.width() < LIST_POINTS + MIDDLE_POINTS_MIN {
            let split = area.top() + area.height() * NARROW_LIST_SHARE;
            return Self {
                list: area.with_max_y(split),
                middle: None,
                details: Some(area.with_min_y(split)),
            };
        }
        let list = area.with_max_x(from.x);
        if area.width() < LIST_POINTS + MIDDLE_POINTS_MIN + DETAILS_POINTS {
            let split = area.top() + area.height() * NARROW_LIST_SHARE;
            let right = area.with_min_x(from.x);
            return Self {
                list,
                middle: Some(right.with_max_y(split)),
                details: Some(right.with_min_y(split)),
            };
        }
        let to = area.right() - DETAILS_POINTS;
        Self {
            list,
            middle: Some(Rect::from_min_max(from, pos2(to, area.bottom()))),
            details: Some(area.with_min_x(to)),
        }
    }

    /// The parts of `area` in a window whose Inspector shows the details: they have no place here, at any width. A narrow page
    /// is the list alone, with the starts under it where `is_empty`.
    pub(super) fn beside_inspector(area: Rect, is_empty: bool) -> Self {
        let (list, middle) = if area.width() >= LIST_POINTS + MIDDLE_POINTS_MIN {
            let split = area.left() + LIST_POINTS;
            (area.with_max_x(split), Some(area.with_min_x(split)))
        } else if is_empty {
            let split = area.top() + area.height() * NARROW_LIST_SHARE;
            (area.with_max_y(split), Some(area.with_min_y(split)))
        } else {
            (area, None)
        };
        Self { list, middle, details: None }
    }
}

/// The lines between the parts.
pub(super) fn lines(ui: &Ui, area: Rect, parts: &Parts) {
    let tokens = ve_theme::Tokens::of_ui(ui);
    let line = Stroke::new(tokens.stroke.thin, tokens.colors.line);
    ui.painter().hline(area.x_range(), area.top(), line);
    for part in [parts.middle, parts.details].into_iter().flatten() {
        if part.top() > area.top() {
            ui.painter().hline(part.x_range(), part.top(), line);
        } else {
            ui.painter().vline(part.left(), area.y_range(), line);
        }
    }
}
