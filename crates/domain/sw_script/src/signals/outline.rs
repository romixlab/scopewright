//! A drawing given by its outline, as a picture of cells: how much of each the drawing covers.
//!
//! The outline is rings of points, as the outlines of a font's letters are, filled by their winding: a ring inside another
//! that goes round the other way is a hole. Each row is cut into a few lines across. Along a line the covered spans are
//! exact, so an edge across a cell gives the cell its share.

use super::{SignalError, Work, counted, single, work};

/// Most cells of a picture.
pub const CELLS_MAX: usize = 1_000_000;

/// Lines across each row of cells, whose spans make the row's share.
const LINES_A_ROW: u8 = 4;

/// Where a line across crosses the outline: its `x`, and 1 or -1 by the direction of the edge.
type Crossing = (f32, i32);
type Point = [f32; 2];

/// How much of each cell a drawing covers, 0 to 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// Row by row from the top left.
    cells: Vec<f32>,
    columns: usize,
    rows: usize,
}

impl Picture {
    /// The work of a picture of so many `columns` and `rows` of an outline of `points` points.
    ///
    /// # Errors
    ///
    /// [SignalError::Outside] for a picture of no cell or more than [CELLS_MAX], [SignalError::TooMuch] for too much work.
    pub fn work((columns, rows): (i64, i64), points: usize) -> Result<Work, SignalError> {
        let (columns, rows) = sizes(columns, rows)?;
        let looks = rows
            .checked_mul(usize::from(LINES_A_ROW))
            .and_then(|lines| lines.checked_mul(points.saturating_add(columns)));
        work(looks.ok_or(SignalError::TooMuch)?)
    }

    /// The picture of the drawing with the outline `rings`, each `x, y, x, y`, `y` upwards; the outline's box fills it.
    ///
    /// # Errors
    ///
    /// [SignalError::Outside] for a picture of no cell or more than [CELLS_MAX], [SignalError::NoPoints] for a ring that
    /// is none, [SignalError::NotFinite] for a point that is nowhere.
    pub fn of_outline(rings: &[Vec<f64>], (columns, rows): (i64, i64)) -> Result<Self, SignalError> {
        let (columns, rows) = sizes(columns, rows)?;
        let rings = rings.iter().map(|ring| points(ring)).collect::<Result<Vec<_>, _>>()?;
        let mut cells = vec![0.0; columns * rows];
        let [left, right, bottom, top] = bounds(&rings).ok_or(SignalError::NoPoints)?;
        let across = |x: f32| (x - left) / (right - left) * whole(columns);
        let row_height = (top - bottom) / whole(rows);
        for (at, row) in cells.chunks_exact_mut(columns).enumerate() {
            for line in 0..LINES_A_ROW {
                let y = top - (whole(at) + (f32::from(line) + 0.5) / f32::from(LINES_A_ROW)) * row_height;
                fill(row, &crossings(&rings, y), (across, 1.0 / f32::from(LINES_A_ROW)));
            }
        }
        Ok(Self { cells, columns, rows })
    }

    /// The bytes it holds.
    #[must_use]
    pub fn held(&self) -> usize {
        size_of_val(self.cells.as_slice())
    }

    /// The shares of the cells of `column`, counted from 0 at the left, from the top down.
    ///
    /// # Errors
    ///
    /// [SignalError::Outside] for a column it has not.
    pub fn cells(&self, column: i64) -> Result<Vec<f64>, SignalError> {
        let column = counted(column, "a column of the picture, from 0", (0, self.columns - 1))?;
        let cells = self.cells.iter().skip(column).step_by(self.columns);
        Ok(cells.take(self.rows).map(|cell| f64::from(*cell)).collect())
    }
}

fn sizes(columns: i64, rows: i64) -> Result<(usize, usize), SignalError> {
    let columns = counted(columns, "columns of a picture", (1, CELLS_MAX))?;
    Ok((columns, counted(rows, "rows of a picture of so many columns", (1, CELLS_MAX / columns))?))
}

/// `cells`, at most [CELLS_MAX], as a number to compute with.
#[expect(clippy::cast_precision_loss, reason = "at most a million, exact in an f32")]
fn whole(cells: usize) -> f32 {
    cells as f32
}

/// The points of `ring`.
fn points(ring: &[f64]) -> Result<Vec<Point>, SignalError> {
    let (points, rest) = ring.as_chunks::<2>();
    if points.is_empty() || !rest.is_empty() {
        return Err(SignalError::NoPoints);
    }
    let points: Vec<Point> = points.iter().map(|point| point.map(single)).collect();
    if points.iter().flatten().all(|of| of.is_finite()) {
        Ok(points)
    } else {
        Err(SignalError::NotFinite)
    }
}

/// The left, right, bottom and top of `rings`; `None` when they span no width or height.
fn bounds(rings: &[Vec<Point>]) -> Option<[f32; 4]> {
    let start = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
    let of = rings.iter().flatten().fold(start, |[left, right, bottom, top], [x, y]| {
        [left.min(*x), right.max(*x), bottom.min(*y), top.max(*y)]
    });
    (of[0] < of[1] && of[2] < of[3]).then_some(of)
}

/// Where the line across at `y` crosses `rings`, left to right.
fn crossings(rings: &[Vec<Point>], y: f32) -> Vec<Crossing> {
    let mut crossings = Vec::new();
    for ring in rings {
        let ends = ring.iter().skip(1).chain(ring.first());
        for ([ax, ay], [bx, by]) in ring.iter().zip(ends) {
            if (*ay <= y) != (*by <= y) {
                let x = ax + (y - ay) / (by - ay) * (bx - ax);
                crossings.push((x, if by > ay { 1 } else { -1 }));
            }
        }
    }
    crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
    crossings
}

/// Adds `weight` times the share of each cell of `row` that lies inside the outline between `crossings`, which `across`
/// turns into cells.
fn fill(row: &mut [f32], crossings: &[Crossing], (across, weight): (impl Fn(f32) -> f32, f32)) {
    let (mut winding, mut from) = (0, 0.0);
    for (x, direction) in crossings {
        let was_inside = winding != 0;
        winding += direction;
        match (was_inside, winding != 0) {
            (false, true) => from = across(*x),
            (true, false) => add_span(row, (from, across(*x)), weight),
            _ => {}
        }
    }
}

/// Adds `weight` times the share of each cell of `row` that the span from `from` to `to`, in cells, covers.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a cell of the row, from 0")]
fn add_span(row: &mut [f32], (from, to): (f32, f32), weight: f32) {
    let first = from.max(0.0).floor() as usize;
    for (at, cell) in row.iter_mut().enumerate().skip(first) {
        let start = whole(at);
        if start >= to {
            break;
        }
        *cell += weight * (to.min(start + 1.0) - from.max(start)).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of 4, and in it one of 2 that goes round the other way: a hole.
    const FRAME: [[f64; 8]; 2] = [[0.0, 0.0, 4.0, 0.0, 4.0, 4.0, 0.0, 4.0], [1.0, 1.0, 1.0, 3.0, 3.0, 3.0, 3.0, 1.0]];

    #[test]
    fn a_ring_inside_another_is_a_hole() {
        let picture = Picture::of_outline(&FRAME.map(|ring| ring.to_vec()), (4, 4)).expect("a picture");
        assert_eq!(picture.cells(0), Ok(vec![1.0; 4]));
        assert_eq!(picture.cells(1), Ok(vec![1.0, 0.0, 0.0, 1.0]));
        assert!(picture.cells(4).is_err());
    }

    #[test]
    fn an_edge_across_a_cell_gives_it_its_share() {
        let picture = Picture::of_outline(&[FRAME[0].to_vec(), vec![6.0, 4.0]], (2, 1)).expect("a picture");
        assert_eq!(picture.cells(0), Ok(vec![1.0]));
        let share = picture.cells(1).expect("a column")[0];
        assert!((share - 1.0 / 3.0).abs() < 1e-6, "{share}");
    }

    #[test]
    fn an_outline_of_nothing_and_a_picture_too_large_are_refused() {
        assert_eq!(Picture::of_outline(&[], (4, 4)), Err(SignalError::NoPoints));
        assert_eq!(Picture::of_outline(&[vec![1.0]], (4, 4)), Err(SignalError::NoPoints));
        assert_eq!(Picture::of_outline(&[vec![f64::NAN, 1.0]], (4, 4)), Err(SignalError::NotFinite));
        assert!(Picture::of_outline(&[FRAME[0].to_vec()], (1_001, 1_000)).is_err());
        assert_eq!(Picture::work((1_000, 1_000), 100_000), Err(SignalError::TooMuch));
    }
}
