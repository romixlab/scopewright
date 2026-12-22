//! The wordmark as an image: how much of each cell its outline covers, filled by winding as the font fills it.
//!
//! Each row is cut into a few lines across; along a line the covered spans are exact, so an edge across a cell gives
//! the cell its share.

use crate::outline::CONTOURS;

/// Lines across each row of cells, whose spans make the row's coverage.
const LINES_A_ROW: u16 = 4;

/// Where a line across the word crosses the outline: its `x`, and +1 or -1 by the edge's direction.
type Crossing = (f32, i32);

/// The box around the outline: its left, right, bottom and top, in the outline's units.
pub(crate) fn bounds() -> [f32; 4] {
    let mut bounds = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
    for [x, y] in CONTOURS.iter().flat_map(|contour| points(contour)) {
        bounds = [bounds[0].min(x), bounds[1].max(x), bounds[2].min(y), bounds[3].max(y)];
    }
    bounds
}

/// The points of `contour`, `x` then `y`.
pub(crate) fn points(contour: &[i16]) -> impl Iterator<Item = [f32; 2]> + '_ {
    contour.chunks_exact(2).map(|p| match p {
        [x, y] => [f32::from(*x), f32::from(*y)],
        _ => unreachable!("chunks of 2"),
    })
}

/// How much of each cell the wordmark covers, 0 to 1, in an image `columns` wide and `rows` high whose cells run
/// row by row from the top left; the outline's box fills the image.
pub(crate) fn coverage(columns: u16, rows: u16) -> Vec<f32> {
    let [left, right, bottom, top] = bounds();
    let mut image = vec![0.0; usize::from(columns) * usize::from(rows)];
    let mut crossings = Vec::new();
    let to_cells = |x: f32| (x - left) / (right - left) * f32::from(columns);
    let row_height = (top - bottom) / f32::from(rows);
    for (at, row) in image.chunks_exact_mut(usize::from(columns)).enumerate() {
        for line in 0..LINES_A_ROW {
            let y = top - (at as f32 + (f32::from(line) + 0.5) / f32::from(LINES_A_ROW)) * row_height;
            crossings_at(y, &mut crossings);
            fill(row, &crossings, (to_cells, 1.0 / f32::from(LINES_A_ROW)));
        }
    }
    image
}

/// Where the line across at `y` crosses the outline, left to right, into `crossings`.
fn crossings_at(y: f32, crossings: &mut Vec<Crossing>) {
    crossings.clear();
    for contour in CONTOURS {
        let ends = points(contour).skip(1).chain(points(contour).take(1));
        for ([ax, ay], [bx, by]) in points(contour).zip(ends) {
            if (ay <= y) != (by <= y) {
                let x = ax + (y - ay) / (by - ay) * (bx - ax);
                crossings.push((x, if by > ay { 1 } else { -1 }));
            }
        }
    }
    crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
}

/// Adds `weight` times the share of each cell of `row` the line inside the outline covers, between `crossings` in the
/// outline's units, which `to_cells` turns into cells.
fn fill(row: &mut [f32], crossings: &[Crossing], (to_cells, weight): (impl Fn(f32) -> f32, f32)) {
    let mut winding = 0;
    let mut from = 0.0;
    for &(x, direction) in crossings {
        let inside = winding != 0;
        winding += direction;
        match (inside, winding != 0) {
            (false, true) => from = to_cells(x),
            (true, false) => add_span(row, (from, to_cells(x)), weight),
            _ => {}
        }
    }
}

/// Adds `weight` times the share of each cell of `row` that the span from `from` to `to`, in cells, covers.
fn add_span(row: &mut [f32], (from, to): (f32, f32), weight: f32) {
    let first = from.max(0.0).floor() as usize;
    for (at, cell) in row.iter_mut().enumerate().skip(first) {
        let start = at as f32;
        if start >= to {
            break;
        }
        *cell += weight * (to.min(start + 1.0) - from.max(start)).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_is_covered_and_the_space_around_the_word_is_not() {
        let (columns, rows) = (110, 10);
        let image = coverage(columns, rows);
        let at = |column: u16, row: u16| image[usize::from(row) * usize::from(columns) + usize::from(column)];
        // The S's top bar runs along its x-height, the line of the row just under the i's dot.
        assert!(at(4, 4) > 0.9, "the S's bar is ink: {}", at(4, 4));
        assert!(at(4, 0) < 0.01, "over the S is no ink: {}", at(4, 0));
        let total: f32 = image.iter().sum();
        assert!(total > 0.2 * f32::from(columns * rows), "the letters fill much of the box: {total}");
        assert!(image.iter().all(|cell| (0.0..=1.0001).contains(cell)), "a share of a cell lies between 0 and 1");
    }
}
