//! Where the rows are scrolled to. The table widget is given the rows in view alone, so the length of a table costs
//! nothing; what moves them is here.

use egui::{CornerRadius, Id, Rect, Sense, Ui, WidgetInfo, pos2};
use eventfull_dataset::{RowCount, RowIndex};
use std::ops::Range;

/// What the bar is called.
const BAR: &str = "Scroll the rows";

/// The first row in view, and whether the view follows the end of a table that grows.
#[derive(Debug, Clone, Default)]
pub(super) struct Scroll {
    top: RowIndex,
    /// How many rows there were at the last frame, and how many of them fit.
    count: RowCount,
    fits: RowCount,
    /// Whether the last row is in view.
    at_end: bool,
    /// What the wheel turned that is less than a row, in rows.
    rest: f32,
}

impl Scroll {
    /// Takes the length `count` of the table and how many rows fit. Rows that came move the view only while its end was
    /// in view.
    pub(super) fn settle(&mut self, count: RowCount, fits: RowCount, is_growing: bool) {
        let follows = self.at_end && (is_growing || count != self.count);
        (self.count, self.fits) = (count, fits);
        self.go(if follows { self.last_top() } else { self.top });
    }

    /// The rows in view.
    pub(super) fn rows(&self) -> Range<RowIndex> {
        let end = self.top.get().saturating_add(self.fits.get()).min(self.count.get());
        self.top..RowIndex::new(end)
    }

    /// Whether every row is in view.
    pub(super) fn shows_all(&self) -> bool {
        self.count <= self.fits
    }

    /// Makes `top` the first row in view, or the last that leaves no empty room under the rows.
    pub(super) fn go(&mut self, top: RowIndex) {
        self.top = top.min(self.last_top());
        self.at_end = self.top == self.last_top();
    }

    /// Moves by `rows`, down for more than 0.
    pub(super) fn step(&mut self, rows: i64) {
        self.go(RowIndex::new(self.top.get().saturating_add_signed(rows)));
    }

    /// Moves by the rows in view but one, so that one stays to go by.
    pub(super) fn page(&mut self, is_down: bool) {
        let rows = i64::try_from(self.fits.get().saturating_sub(1).max(1)).unwrap_or(i64::MAX);
        self.step(if is_down { rows } else { -rows });
    }

    /// Scrolls no further than it takes to have `row` in view.
    pub(super) fn reveal(&mut self, row: RowIndex) {
        if row < self.top {
            self.go(row);
        } else if row >= self.rows().end {
            self.go(RowIndex::new(row.get().saturating_add(1).saturating_sub(self.fits.get())));
        }
    }

    /// Puts `row` a third below the top, so that what comes before it shows too.
    pub(super) fn show(&mut self, row: RowIndex) {
        self.go(RowIndex::new(row.get().saturating_sub(self.fits.get() / 3)));
    }

    /// Takes the wheel turned over `area`, whose rows are `row_points` high. At an end it is left to what is around.
    pub(super) fn wheel(&mut self, ui: &Ui, area: Rect, row_points: f32) {
        if self.shows_all() || !ui.rect_contains_pointer(area) {
            return;
        }
        let turned = ui.input(|i| i.smooth_scroll_delta.y);
        if turned == 0.0 {
            return;
        }
        let is_stuck = if turned > 0.0 { self.top == RowIndex::new(0) } else { self.at_end };
        if is_stuck {
            self.rest = 0.0;
            return;
        }
        let rows = self.rest - turned / row_points;
        self.rest = rows.fract();
        self.step(rows.trunc() as i64);
        ui.input_mut(|i| i.smooth_scroll_delta.y = 0.0);
    }

    /// The bar in `rect`; its thumb is as long as the share of the rows in view.
    pub(super) fn bar(&mut self, ui: &Ui, id: Id, rect: Rect) {
        let last = self.last_top().get();
        if last == 0 {
            return;
        }
        let style = ui.spacing().scroll;
        let track = Rect::from_x_y_ranges(rect.left() + style.bar_inner_margin..=rect.right() - style.bar_outer_margin, rect.y_range());
        let share = self.fits.get() as f64 / self.count.get().max(1) as f64;
        let thumb_points = (f64::from(track.height()) * share) as f32;
        let thumb_points = thumb_points.max(style.handle_min_length).min(track.height());
        let travel = f64::from((track.height() - thumb_points).max(1.0));
        let thumb = |top: RowIndex| {
            let y = track.top() + (top.get() as f64 / last as f64 * travel) as f32;
            Rect::from_x_y_ranges(track.x_range(), y..=y + thumb_points)
        };
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let top = self.top.get() as f64;
        response.widget_info(|| WidgetInfo::slider(true, top, BAR));
        let grab_id = id.with("grab");
        if let Some(pointer) = response.interact_pointer_pos() {
            // Where the thumb is held, and where the pointer was when it last moved the rows.
            let held = ui.data(|data| data.get_temp::<(f32, f32)>(grab_id));
            let held = held.filter(|_| !ui.input(|i| i.pointer.any_pressed()));
            let (grab, was) = held.map(|(grab, was)| (grab, Some(was))).unwrap_or_else(|| {
                let now = thumb(self.top);
                if now.y_range().contains(pointer.y) {
                    (pointer.y - now.top(), Some(pointer.y))
                } else {
                    (thumb_points / 2.0, None)
                }
            });
            ui.data_mut(|data| data.insert_temp(grab_id, (grab, pointer.y)));
            // A point is thousands of rows of a long table, so a pointer that rests moves none.
            if was.is_none_or(|was| (pointer.y - was).abs() > 0.0) {
                let share = f64::from(pointer.y - grab - track.top()) / travel;
                self.go(RowIndex::new((share.clamp(0.0, 1.0) * last as f64).round() as u64));
            }
        }
        let radius = CornerRadius::same((style.bar_width / 2.0) as u8);
        ui.painter().rect_filled(track, radius, ui.visuals().extreme_bg_color);
        let now = thumb(self.top);
        let now = Rect::from_min_max(pos2(track.left(), now.top()), now.max);
        ui.painter().rect_filled(now, radius, ui.style().interact(&response).bg_fill);
    }

    /// The room the bar takes, points.
    pub(super) fn bar_points(ui: &Ui) -> f32 {
        let style = ui.spacing().scroll;
        style.bar_inner_margin + style.bar_width + style.bar_outer_margin
    }

    /// The first row in view when the last one is in view too.
    fn last_top(&self) -> RowIndex {
        RowIndex::new(self.count.get().saturating_sub(self.fits.get()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scroll(count: u64, is_growing: bool) -> Scroll {
        let mut scroll = Scroll::default();
        scroll.settle(RowCount::new(count), RowCount::new(10), is_growing);
        scroll
    }

    fn grow(scroll: &mut Scroll, count: u64) -> Range<u64> {
        scroll.settle(RowCount::new(count), RowCount::new(10), true);
        scroll.rows().start.get()..scroll.rows().end.get()
    }

    #[test]
    fn the_end_is_followed_only_while_it_is_in_view() {
        let mut scroll = scroll(5, true);
        assert_eq!(grow(&mut scroll, 25), 15..25);
        scroll.step(-3);
        assert_eq!(grow(&mut scroll, 40), 12..22, "the rows read stay where they are");
        scroll.go(RowIndex::new(u64::MAX));
        assert_eq!(grow(&mut scroll, 50), 40..50);
    }

    #[test]
    fn a_long_table_opens_at_its_start() {
        let mut scroll = scroll(1_000, true);
        assert_eq!(grow(&mut scroll, 1_001), 0..10);
    }

    #[test]
    fn the_last_rows_of_a_table_that_ends_are_followed_too() {
        let mut scroll = scroll(20, true);
        scroll.go(RowIndex::new(10));
        scroll.settle(RowCount::new(23), RowCount::new(10), false);
        assert_eq!(scroll.rows(), RowIndex::new(13)..RowIndex::new(23));
    }

    #[test]
    fn a_row_is_revealed_with_the_least_move() {
        let mut scroll = scroll(100, false);
        scroll.reveal(RowIndex::new(10));
        assert_eq!(scroll.rows(), RowIndex::new(1)..RowIndex::new(11));
        scroll.reveal(RowIndex::new(5));
        assert_eq!(scroll.rows().start, RowIndex::new(1), "it was in view");
        scroll.reveal(RowIndex::new(0));
        assert_eq!(scroll.rows().start, RowIndex::new(0));
    }

    #[test]
    fn the_longest_table_does_not_overflow() {
        let mut scroll = scroll(u64::MAX, false);
        scroll.step(i64::MAX);
        scroll.page(true);
        scroll.go(RowIndex::new(u64::MAX));
        assert_eq!(scroll.rows().end, RowIndex::new(u64::MAX));
        scroll.reveal(RowIndex::new(0));
        assert_eq!(scroll.rows().start, RowIndex::new(0));
    }
}
