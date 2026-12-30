//! The lines of a table whose rows may be open: a row has one line, and an open one has more below it. All lines are of one
//! height, so what is in sight follows from the scroll offset alone.

/// Where a line belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct At {
    /// The row.
    pub(super) row: usize,
    /// Which of the lines below the row it is; `None` for the row's own.
    pub(super) below: Option<usize>,
}

/// The rows and how many lines the open ones have below them. The work grows with the open rows, never with all.
#[derive(Debug, Clone, Default)]
pub(super) struct Folds {
    rows: usize,
    /// The open rows in ascending order, each with its lines below.
    open: Vec<(usize, usize)>,
}

impl Folds {
    /// `rows` rows, of which those of `open` have so many lines below them, in ascending order.
    pub(super) fn new(rows: usize, open: impl Iterator<Item = (usize, usize)>) -> Self {
        Self { rows, open: open.collect() }
    }

    /// How many lines there are.
    pub(super) fn total(&self) -> usize {
        self.rows + self.open.iter().map(|(_, below)| below).sum::<usize>()
    }

    /// The line of `row` itself.
    pub(super) fn line_of(&self, row: usize) -> usize {
        row + self.open.iter().take_while(|(open, _)| *open < row).map(|(_, below)| below).sum::<usize>()
    }

    /// What the line `line` shows.
    pub(super) fn at(&self, line: usize) -> At {
        // the lines below the open rows passed so far
        let mut passed = 0;
        for (row, below) in &self.open {
            let own = row + passed;
            if line <= own {
                break;
            }
            if line <= own + below {
                return At { row: *row, below: Some(line - own - 1) };
            }
            passed += below;
        }
        At { row: line - passed, below: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_is_a_row_or_lies_below_an_open_one() {
        let folds = Folds::new(4, [(1, 2), (3, 1)].into_iter());
        let lines: Vec<_> = (0..folds.total()).map(|line| folds.at(line)).map(|at| (at.row, at.below)).collect();
        let expected = [(0, None), (1, None), (1, Some(0)), (1, Some(1)), (2, None), (3, None), (3, Some(0))];
        assert_eq!(lines, expected);
        assert_eq!([0, 1, 2, 3].map(|row| folds.line_of(row)), [0, 1, 4, 5]);
    }

    #[test]
    fn without_open_rows_a_line_is_a_row() {
        let folds = Folds::new(20_000, core::iter::empty());
        assert_eq!(folds.total(), 20_000);
        assert_eq!(folds.at(19_999), At { row: 19_999, below: None });
    }
}
