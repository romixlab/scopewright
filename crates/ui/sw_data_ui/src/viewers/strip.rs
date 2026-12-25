//! Rows of one height, of which only those in view are laid out, however many there are.
//!
//! egui's own scroll area counts in points of 32 bits: at the end of 2 GiB of bytes, rows would jump by many at once.
//! Here the place is the number of the first row in view.

use egui::{EventFilter, Key, Modifiers, Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, WidgetType, pos2, vec2};
use ve_theme::{Tip, Tokens, shows_focus};
use ww_si::units::{Char, Row};
use ww_si::{Count, Index};

/// Most rows laid out in a frame, however high the room is.
const ROWS_SHOWN_MAX: Count<Row, u64> = Count::new(400);
/// How far a press of an arrow key moves the rows sideways.
const ASIDE_STEP: Count<Char, u32> = Count::new(8);

/// What a key asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// One row up.
    RowUp,
    /// One row down.
    RowDown,
    /// What is in view, up.
    PageUp,
    /// What is in view, down.
    PageDown,
    /// The start.
    First,
    /// The end.
    Last,
    /// To the start of the rows.
    Left,
    /// To the end of the rows.
    Right,
}

/// The keys that move through a file.
const KEYS: [(Key, Step); 8] = [
    (Key::ArrowUp, Step::RowUp),
    (Key::ArrowDown, Step::RowDown),
    (Key::PageUp, Step::PageUp),
    (Key::PageDown, Step::PageDown),
    (Key::Home, Step::First),
    (Key::End, Step::Last),
    (Key::ArrowLeft, Step::Left),
    (Key::ArrowRight, Step::Right),
];

/// The step the person's key asks of the view in `area`. A view takes keys while it has the focus, or while the
/// pointer is on it and nothing else has the focus; a press on it gives it the focus.
pub(super) fn asked_step(ui: &Ui, area: &Response) -> Option<Step> {
    let is_under_pointer = ui.rect_contains_pointer(area.rect);
    if is_under_pointer && ui.input(|input| input.pointer.primary_pressed()) {
        area.request_focus();
    }
    let keeps = EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(area.id, keeps));
    let is_nobodys = ui.memory(|memory| memory.focused().is_none());
    if !area.has_focus() && !(is_under_pointer && is_nobodys) {
        return None;
    }
    ui.input_mut(|input| KEYS.iter().find(|(key, _)| input.consume_key(Modifiers::NONE, *key)).map(|(_, step)| *step))
}

/// The room of a view that takes keys, called `name` for a screen reader. Call it before what is drawn in `room`, so
/// that this lies on top and gets its clicks.
pub(super) fn key_area(ui: &Ui, room: Rect, name: &str) -> Response {
    let area = ui.interact(room, ui.id().with("keys"), Sense::click());
    area.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, name));
    if shows_focus(&area) {
        let t = Tokens::of_ui(ui);
        let ring = Stroke::new(t.stroke.thin, t.colors.focus);
        ui.painter().rect_stroke(room, t.radius.s, ring, StrokeKind::Inside);
    }
    area
}

/// A step that leads out of the rows there are: a view that holds only a part of its file goes on to another part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Beyond {
    /// To the start of the file.
    First,
    /// To the end of the file.
    Last,
    /// Up from the first row.
    Before,
    /// Down from the last row.
    After,
}

/// What a frame of a [Strip] shows.
pub(super) struct Rows<'a> {
    /// What the rows are, for a screen reader.
    pub(super) name: &'a str,
    /// How many there are.
    pub(super) total: Count<Row, u64>,
}

/// How many rows are in view, and the first row when the last one is.
#[derive(Clone, Copy)]
struct Fit {
    rows: Count<Row, u64>,
    last_top: Index<Row, u64>,
}

/// Where a view of rows stands.
#[derive(Default)]
pub(super) struct Strip {
    top: Index<Row, u64>,
    aside: Count<Char, u32>,
    /// What the wheel moved that was less than a row.
    rest_points: f32,
}

impl Strip {
    /// The first row in view.
    pub(super) fn top(&self) -> Index<Row, u64> {
        self.top
    }

    /// How many characters of each row are left of the view.
    pub(super) fn aside(&self) -> Count<Char, u32> {
        self.aside
    }

    /// Goes to the first row.
    pub(super) fn to_first(&mut self) {
        self.top = Index::new(0);
    }

    /// Goes to the last row; the next frame knows how many fit above it.
    pub(super) fn to_last(&mut self) {
        self.top = Index::new(u64::MAX);
    }

    /// Draws the rows in view with `row`, in all the room `ui` has left, and moves by the wheel, the keys and the bar
    /// at the right.
    pub(super) fn ui(&mut self, ui: &mut Ui, rows: &Rows<'_>, mut row: impl FnMut(&mut Ui, Index<Row, u64>)) -> Option<Beyond> {
        let t = Tokens::of_ui(ui);
        let height = t.type_scale.monospace.line_height;
        let room = ui.available_rect_before_wrap();
        let area = key_area(ui, room, rows.name);
        let in_view = ((room.height() / height).floor().max(1.0) as u64).min(ROWS_SHOWN_MAX.get());
        let fit = Fit {
            rows: Count::new(in_view),
            last_top: Index::new(rows.total.get().saturating_sub(in_view)),
        };
        self.top = self.top.min(fit.last_top);
        let beyond = asked_step(ui, &area).and_then(|step| self.go(step, fit));
        self.wheel(ui, room, (height, fit));

        let (text, bar) = room.split_left_right_at_x((room.right() - ui.spacing().scroll.bar_width - t.space.xs).max(room.left()));
        let mut inner = ui.new_child(UiBuilder::new().id_salt("rows in view").max_rect(text));
        inner.shrink_clip_rect(text);
        inner.spacing_mut().item_spacing.y = 0.0;
        let end = self.top.get().saturating_add(in_view).saturating_add(1).min(rows.total.get());
        for at in self.top.get()..end {
            row(&mut inner, Index::new(at));
        }
        self.bar(ui, bar, (rows.total, fit));
        ui.advance_cursor_after_rect(room);
        beyond
    }

    /// Takes `step`; the answer says where it leads out of the rows.
    fn go(&mut self, step: Step, fit: Fit) -> Option<Beyond> {
        let (top, last) = (self.top.get(), fit.last_top.get());
        // One row stays in view, so that the eye finds its place.
        let page = fit.rows.get().saturating_sub(1).max(1);
        let (to, beyond) = match step {
            Step::RowUp => (top.saturating_sub(1), (top == 0).then_some(Beyond::Before)),
            Step::PageUp => (top.saturating_sub(page), (top == 0).then_some(Beyond::Before)),
            Step::RowDown => (top.saturating_add(1), (top >= last).then_some(Beyond::After)),
            Step::PageDown => (top.saturating_add(page), (top >= last).then_some(Beyond::After)),
            Step::First => (0, Some(Beyond::First)),
            Step::Last => (last, Some(Beyond::Last)),
            Step::Left => {
                self.aside = self.aside.saturating_sub(ASIDE_STEP);
                (top, None)
            }
            Step::Right => {
                self.aside = self.aside.saturating_add(ASIDE_STEP);
                (top, None)
            }
        };
        self.top = Index::new(to.min(last));
        beyond
    }

    fn wheel(&mut self, ui: &Ui, room: Rect, (height, fit): (f32, Fit)) {
        if !ui.rect_contains_pointer(room) {
            return;
        }
        self.rest_points -= ui.input_mut(|input| core::mem::take(&mut input.smooth_scroll_delta.y));
        let moved = (self.rest_points / height).trunc();
        self.rest_points -= moved * height;
        let by = moved.abs() as u64;
        let top = self.top.get();
        let to = if moved < 0.0 {
            top.saturating_sub(by)
        } else {
            top.saturating_add(by)
        };
        self.top = Index::new(to.min(fit.last_top.get()));
    }

    /// The bar at the right: how far down the view is, and a drag to anywhere.
    fn bar(&mut self, ui: &Ui, track: Rect, (total, fit): (Count<Row, u64>, Fit)) {
        let last = fit.last_top.get();
        if last == 0 {
            return;
        }
        let t = Tokens::of_ui(ui);
        let share = (fit.rows.get() as f64 / total.get() as f64) as f32;
        let long = (track.height() * share).max(t.space.xxl);
        let free = track.height() - long;
        if free <= 0.0 {
            return;
        }
        let bar = ui.interact(track, ui.id().with("bar"), Sense::drag());
        bar.widget_info(|| WidgetInfo::labeled(WidgetType::ScrollBar, true, "Place in the file"));
        if let Some(pointer) = bar.interact_pointer_pos() {
            let part = ((pointer.y - track.top() - long / 2.0) / free).clamp(0.0, 1.0);
            self.top = Index::new(((f64::from(part) * last as f64).round() as u64).min(last));
        }
        let from = track.top() + (self.top.get() as f64 / last as f64) as f32 * free;
        let handle = Rect::from_min_size(pos2(track.left(), from), vec2(track.width(), long));
        let is_held = bar.hovered() || bar.dragged();
        let ink = if is_held { t.colors.text_muted } else { t.colors.line_strong };
        ui.painter().rect_filled(handle, t.radius.s, ink);
        Tip::new("Place in the file").text("Drag it to move through the file.").show(bar);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIT: Fit = Fit { rows: Count::new(10), last_top: Index::new(90) };

    #[test]
    fn a_page_keeps_a_row_in_view_and_no_step_leaves_the_rows() {
        let mut strip = Strip::default();
        assert_eq!(strip.go(Step::PageDown, FIT), None);
        assert_eq!(strip.top(), Index::new(9));
        assert_eq!(strip.go(Step::Last, FIT), Some(Beyond::Last));
        assert_eq!(strip.top(), Index::new(90));
        assert_eq!(strip.go(Step::RowDown, FIT), Some(Beyond::After));
        assert_eq!(strip.top(), Index::new(90));
        assert_eq!(strip.go(Step::First, FIT), Some(Beyond::First));
        assert_eq!(strip.go(Step::RowUp, FIT), Some(Beyond::Before));
        assert_eq!(strip.top(), Index::new(0));
    }

    #[test]
    fn arrows_to_the_side_move_the_text_and_not_the_rows() {
        let mut strip = Strip::default();
        strip.go(Step::Right, FIT);
        strip.go(Step::Right, FIT);
        assert_eq!((strip.aside(), strip.top()), (Count::new(16), Index::new(0)));
        for _ in 0..3 {
            strip.go(Step::Left, FIT);
        }
        assert_eq!(strip.aside(), Count::new(0));
    }
}
