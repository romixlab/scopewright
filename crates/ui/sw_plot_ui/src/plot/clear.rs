//! Finds a place in a chart where no curve runs, for what lies over it.

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use ww_si::Count;
use ww_si::units::{Item, Step};

/// The side of a cell that a curve covers or leaves free, in points.
const CELL: f32 = 8.0;
/// What stays free between the edge of the area and what is placed, in points.
const MARGIN: f32 = 6.0;
/// How far one place that is tried is from the next, in points.
const STEP: f32 = 24.0;
/// The most cells of curves that may be covered.
const COVERED_MAX: Count<Item, u32> = Count::new(2);
/// The most of the area's width and height that is taken.
const SHARE_MAX: Vec2 = vec2(0.55, 0.62);

/// The cells of an area that curves run through.
pub(super) struct Covered {
    size: Vec2,
    columns: usize,
    cells: Vec<bool>,
}

/// How many cells `length` points take.
fn cells(length: f32) -> Count<Item, u32> {
    Count::new((length / CELL).ceil().max(1.0) as u32)
}

/// The part of the line from `a` to `b` in an area of `size`.
fn within(a: Pos2, b: Pos2, size: Vec2) -> Option<(Pos2, Pos2)> {
    let (mut from, mut to) = (0.0_f32, 1.0_f32);
    for (at, by, most) in [(a.x, b.x - a.x, size.x), (a.y, b.y - a.y, size.y)] {
        if by.abs() < f32::EPSILON {
            if !(0.0..=most).contains(&at) {
                return None;
            }
            continue;
        }
        let (one, other) = (-at / by, (most - at) / by);
        from = from.max(one.min(other));
        to = to.min(one.max(other));
    }
    (from <= to).then(|| (a + (b - a) * from, a + (b - a) * to))
}

impl Covered {
    /// An area of `size` without a curve.
    pub(super) fn new(size: Vec2) -> Self {
        let columns = cells(size.x).get() as usize;
        Self {
            size,
            columns,
            cells: vec![false; columns * cells(size.y).get() as usize],
        }
    }

    /// Covers what the line from `a` to `b` runs through, both measured from the upper left corner.
    pub(super) fn line(&mut self, a: Pos2, b: Pos2) {
        let Some((a, b)) = within(a, b, self.size) else {
            return;
        };
        let steps = cells((b - a).length() * 2.0).get();
        for step in 0..=steps {
            let at = a + (b - a) * (step as f32 / steps as f32);
            let (column, row) = ((at.x / CELL) as usize, (at.y / CELL) as usize);
            if let Some(cell) = self.cells.get_mut(row * self.columns + column.min(self.columns - 1)) {
                *cell = true;
            }
        }
    }

    /// How many covered cells `rect` lies over.
    fn under(&self, rect: Rect) -> Count<Item, u32> {
        let from = |at: f32| (at / CELL).floor().max(0.0) as usize;
        let columns = from(rect.left())..(cells(rect.right()).get() as usize).min(self.columns);
        let rows = from(rect.top())..cells(rect.bottom()).get() as usize;
        let places = rows.flat_map(|row| columns.clone().map(move |column| row * self.columns + column));
        let covered = places.filter(|at| self.cells.get(*at).copied().unwrap_or_default());
        Count::new(covered.map(|_| 1).sum())
    }

    /// The places along the upper and the lower edge, the corners first.
    fn places(&self, size: Vec2, above: f32) -> impl Iterator<Item = Pos2> + use<> {
        let (left, right) = (MARGIN, (self.size.x - size.x - MARGIN).max(0.0));
        let (top, bottom) = (MARGIN + above, (self.size.y - size.y - MARGIN).max(0.0));
        let corners = [pos2(right, top), pos2(left, top), pos2(right, bottom), pos2(left, bottom)];
        let between = steps(right - left).get();
        let along = move |y: f32| (1..between).map(move |step| pos2(right - step as f32 * STEP, y));
        corners.into_iter().chain(along(top)).chain(along(bottom))
    }

    /// Where something of `size` covers no curve, measured from the upper left corner. `above` stays free at the upper edge.
    /// `None` where it is too large or every place covers one.
    pub(super) fn place(&self, size: Vec2, above: f32) -> Option<Pos2> {
        let most = self.size * SHARE_MAX;
        if size.x > most.x || size.y > most.y {
            return None;
        }
        let covered = self.places(size, above).map(|at| (at, self.under(Rect::from_min_size(at, size))));
        let (at, covered) = covered.min_by_key(|(_, covered)| *covered)?;
        (covered <= COVERED_MAX).then_some(at)
    }

    /// Whether something of `size` at `at` lies in the area and covers no curve.
    pub(super) fn is_free(&self, at: Pos2, size: Vec2) -> bool {
        let rect = Rect::from_min_size(at, size);
        Rect::from_min_size(Pos2::ZERO, self.size).contains_rect(rect) && self.under(rect) <= COVERED_MAX
    }

    /// Where something of `size` covers the least of the curves, however much that is.
    pub(super) fn least(&self, size: Vec2, above: f32) -> Pos2 {
        let least = self.places(size, above).min_by_key(|at| self.under(Rect::from_min_size(*at, size)));
        least.unwrap_or_default()
    }
}

/// How many places that are [STEP] apart fit in `length`.
fn steps(length: f32) -> Count<Step, u32> {
    Count::new((length / STEP).ceil().max(1.0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Vec2 = vec2(400.0, 300.0);
    const SIZE: Vec2 = vec2(100.0, 60.0);

    #[test]
    fn an_empty_area_takes_it_in_the_upper_right_corner() {
        assert_eq!(Covered::new(AREA).place(SIZE, 0.0), Some(pos2(294.0, 6.0)));
        assert_eq!(Covered::new(AREA).place(SIZE, 20.0), Some(pos2(294.0, 26.0)), "under what stays free");
    }

    #[test]
    fn a_line_between_two_far_points_is_not_covered() {
        let mut rising = Covered::new(AREA);
        rising.line(pos2(0.0, 300.0), pos2(400.0, 0.0));
        assert_eq!(rising.place(SIZE, 0.0), Some(pos2(6.0, 6.0)), "the line ends in the upper right corner");
        let mut falling = Covered::new(AREA);
        falling.line(pos2(0.0, 0.0), pos2(400.0, 300.0));
        assert_eq!(falling.place(SIZE, 0.0), Some(pos2(294.0, 6.0)));
    }

    #[test]
    fn a_line_far_beyond_the_area_covers_what_it_crosses() {
        let mut covered = Covered::new(AREA);
        covered.line(pos2(-1e6, 30.0), pos2(1e6, 30.0));
        assert_eq!(covered.place(SIZE, 0.0), Some(pos2(294.0, 234.0)));
        let mut beside = Covered::new(AREA);
        beside.line(pos2(-50.0, -50.0), pos2(500.0, -50.0));
        assert!(covered.is_free(pos2(294.0, 234.0), SIZE) && !covered.is_free(pos2(294.0, 6.0), SIZE));
        assert!(!covered.is_free(pos2(350.0, 234.0), SIZE), "it reaches out of the area");
        assert_eq!(beside.under(Rect::from_min_size(Pos2::ZERO, AREA)), Count::new(0));
    }

    #[test]
    fn what_is_too_large_or_has_no_free_place_is_not_placed() {
        assert_eq!(Covered::new(AREA).place(vec2(300.0, 20.0), 0.0), None);
        assert_eq!(Covered::new(AREA).place(vec2(20.0, 200.0), 0.0), None);
        let mut full = Covered::new(AREA);
        for at in 0..40 {
            let y = at as f32 * CELL;
            full.line(pos2(0.0, y), pos2(400.0, y));
        }
        assert_eq!(full.place(SIZE, 0.0), None);
        // 60 points from 6 on touch nine rows of cells, and from 234 on eight
        assert_eq!(full.least(SIZE, 0.0), pos2(294.0, 234.0));
        assert_eq!(full.least(vec2(100.0, 64.0), 0.0), pos2(294.0, 6.0), "nine rows at both edges: the first corner");
    }
}
