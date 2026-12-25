//! Picking rows with the pointer and the keys, through what all tiles of the table share.

use super::scroll::Scroll;
use crate::picked::Picked;
use egui::{Event, Key, Modifiers, Ui};
use eventfull_dataset::{RowCount, RowIndex};
use std::ops::Range;

/// The one row `row`.
fn one(row: RowIndex) -> Range<RowIndex> {
    row..RowIndex::new(row.get().saturating_add(1))
}

/// `picked` without `row`.
fn without(picked: &Picked, row: RowIndex) -> Picked {
    let mut rest = picked.clone();
    rest.clear_rows();
    let around = |stretch: &Range<RowIndex>| [stretch.start..stretch.end.min(row), stretch.start.max(one(row).end)..stretch.end];
    rest.add_all(picked.rows().iter().flat_map(around));
    rest
}

/// How many rows `picked` has.
pub(super) fn count(picked: &Picked) -> RowCount {
    let counts = picked.rows().iter().map(|stretch| stretch.end.get().saturating_sub(stretch.start.get()));
    RowCount::new(counts.fold(0, u64::saturating_add))
}

/// Where picking goes on from.
#[derive(Debug, Clone, Default)]
pub(super) struct Hand {
    /// The row a stretch picked with Shift starts from.
    from: Option<RowIndex>,
    /// The row picked last, from which the arrow keys go on.
    at: Option<RowIndex>,
    /// The first row of the stretch that [Hand::next_stretch] gave last.
    went: Option<RowIndex>,
}

impl Hand {
    /// Picks `row` as a click with `held` keys does: it alone; with Shift all rows from the one picked before; with
    /// Ctrl it too, or no longer.
    pub(super) fn click(&mut self, picked: &mut Picked, row: RowIndex, held: Modifiers) {
        self.at = Some(row);
        self.went = None;
        let from = self.from.or_else(|| picked.rows().first().map(|stretch| stretch.start));
        if let (true, Some(from)) = (held.shift, from) {
            self.from = Some(from);
            if !held.command {
                picked.clear_rows();
            }
            picked.add_rows(from.min(row)..one(from.max(row)).end);
            return;
        }
        self.from = Some(row);
        if held.command && picked.has_row(row) {
            *picked = without(picked, row);
            return;
        }
        if !held.command {
            picked.clear_rows();
        }
        picked.add_rows(one(row));
    }

    /// The first row of the next picked stretch: each call goes one further, and after the last comes the first.
    pub(super) fn next_stretch(&mut self, picked: &Picked) -> Option<RowIndex> {
        let starts = || picked.rows().iter().map(|stretch| stretch.start);
        let after = self.went.and_then(|went| starts().find(|&start| start > went));
        self.went = after.or_else(|| starts().next());
        self.went
    }

    /// Takes the keys that move the view and the picks of a table of `count` rows. Call it while the
    /// pointer is over the rows and no field has the keyboard.
    pub(super) fn keys(&mut self, ui: &Ui, picked: &mut Picked, scroll: &mut Scroll, count: RowCount) {
        // Ctrl+A picks every row, though few of them were read: a stretch is two numbers.
        if take(ui, Modifiers::COMMAND, Key::A) {
            picked.add_rows(RowIndex::new(0)..RowIndex::new(count.get()));
        }
        if !picked.rows().is_empty() && take(ui, Modifiers::NONE, Key::Escape) {
            picked.clear_rows();
            *self = Self::default();
        }
        for (key, is_down) in [(Key::PageUp, false), (Key::PageDown, true)] {
            if take(ui, Modifiers::NONE, key) {
                scroll.page(is_down);
            }
        }
        for (key, row) in [(Key::Home, 0), (Key::End, u64::MAX)] {
            if take(ui, Modifiers::NONE, key) {
                scroll.go(RowIndex::new(row));
            }
        }
        for (key, rows) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1)] {
            if take(ui, Modifiers::NONE, key) {
                self.arrow(ui, picked, scroll, count, rows);
            }
        }
    }

    /// Goes `rows` on from the row picked last, or scrolls while none is.
    fn arrow(&mut self, ui: &Ui, picked: &mut Picked, scroll: &mut Scroll, count: RowCount, rows: i64) {
        let Some(at) = self.at.filter(|_| !picked.rows().is_empty()) else {
            scroll.step(rows);
            return;
        };
        let last = count.get().saturating_sub(1);
        let to = RowIndex::new(at.get().saturating_add_signed(rows).min(last));
        let shift = Modifiers { shift: ui.input(|i| i.modifiers.shift), ..Modifiers::NONE };
        self.click(picked, to, shift);
        scroll.reveal(to);
    }
}

/// Whether `key` was pressed with `held`; nothing else sees it then.
fn take(ui: &Ui, held: Modifiers, key: Key) -> bool {
    ui.input_mut(|i| i.consume_key(held, key))
}

/// Whether the person asked to copy; nothing else sees it then.
pub(super) fn take_copy(ui: &Ui) -> bool {
    ui.input_mut(|i| {
        let before = i.events.len();
        i.events.retain(|event| !matches!(event, Event::Copy));
        i.events.len() < before
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: Modifiers = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };

    fn rows(picked: &Picked) -> Vec<Range<u64>> {
        picked.rows().iter().map(|stretch| stretch.start.get()..stretch.end.get()).collect()
    }

    #[test]
    fn shift_extends_and_ctrl_adds_or_takes_away() {
        let (mut hand, mut picked) = (Hand::default(), Picked::default());
        let mut click = |row, held| {
            hand.click(&mut picked, RowIndex::new(row), held);
            rows(&picked)
        };
        assert_eq!(click(5, Modifiers::NONE), [5..6]);
        assert_eq!(click(8, Modifiers::SHIFT), [5..9]);
        assert_eq!(click(3, Modifiers::SHIFT), [3..6], "from the same row, the other way");
        assert_eq!(click(20, CTRL), [3..6, 20..21]);
        assert_eq!(click(4, CTRL), [3..4, 5..6, 20..21]);
        assert_eq!(click(7, Modifiers::NONE), [7..8]);
    }

    #[test]
    fn shift_goes_on_from_rows_picked_in_the_plot() {
        let (mut hand, mut picked) = (Hand::default(), Picked::default());
        picked.add_rows(RowIndex::new(10)..RowIndex::new(12));
        hand.click(&mut picked, RowIndex::new(15), Modifiers::SHIFT);
        assert_eq!(rows(&picked), [10..16]);
    }

    #[test]
    fn the_picked_stretches_come_one_after_the_other_and_again() {
        let (mut hand, mut picked) = (Hand::default(), Picked::default());
        assert_eq!(hand.next_stretch(&picked), None);
        picked.add_rows(RowIndex::new(10)..RowIndex::new(12));
        picked.add_rows(RowIndex::new(90)..RowIndex::new(91));
        let went: Vec<_> = (0..3).filter_map(|_| hand.next_stretch(&picked)).map(RowIndex::get).collect();
        assert_eq!(went, [10, 90, 10]);
        assert_eq!(count(&picked), RowCount::new(3));
    }
}
