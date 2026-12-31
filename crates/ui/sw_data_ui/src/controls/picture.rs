//! The pictures of the buttons over a chart, on the grid of 16 by 16 of [ve_theme::segments].

use ve_theme::segments::picture::{Picture, Piece};

/// The frame that most pictures of a tile have.
const FRAME: Piece = Piece::Line(&[(2.5, 2.5), (13.5, 2.5), (13.5, 13.5), (2.5, 13.5), (2.5, 2.5)]);

/// Two axes and a curve.
pub(crate) const CHART: Picture = Picture(&[
    Piece::Line(&[(2.5, 2.5), (2.5, 13.5), (13.5, 13.5)]),
    Piece::Line(&[(4.5, 10.5), (7.0, 6.5), (9.5, 9.0), (13.0, 4.0)]),
]);
/// Lines of a recipe, the first one with an arrow.
pub(crate) const STEPS: Picture = Picture(&[
    Piece::Line(&[(3.0, 4.0), (8.0, 4.0)]),
    Piece::Line(&[(3.0, 8.0), (10.0, 8.0)]),
    Piece::Line(&[(3.0, 12.0), (13.0, 12.0)]),
    Piece::Line(&[(10.5, 2.5), (12.0, 4.0), (10.5, 5.5)]),
]);
/// Fields at the left of a chart.
pub(crate) const INPUTS: Picture = Picture(&[
    FRAME,
    Piece::Line(&[(7.0, 2.5), (7.0, 13.5)]),
    Piece::Line(&[(4.0, 5.5), (5.5, 5.5)]),
    Piece::Line(&[(4.0, 8.0), (5.5, 8.0)]),
    Piece::Line(&[(4.0, 10.5), (5.5, 10.5)]),
]);
/// A curve and a plus.
pub(crate) const ADD_CURVE: Picture = Picture(&[
    Piece::Curve([(2.0, 12.0), (5.0, 12.0), (5.0, 5.0), (8.0, 5.0)]),
    Piece::Curve([(8.0, 5.0), (9.5, 5.0), (10.0, 6.0), (10.6, 7.0)]),
    Piece::Line(&[(12.0, 8.5), (12.0, 13.5)]),
    Piece::Line(&[(9.5, 11.0), (14.5, 11.0)]),
]);
/// Two peaks that touch one line.
pub(crate) const SAME_HEIGHT: Picture = Picture(&[
    Piece::Line(&[(2.0, 3.5), (14.0, 3.5)]),
    Piece::Line(&[(2.0, 13.0), (3.5, 11.0), (5.0, 3.5), (6.5, 11.0), (8.0, 13.0)]),
    Piece::Line(&[(8.0, 13.0), (9.5, 11.0), (11.0, 3.5), (12.5, 11.0), (14.0, 13.0)]),
]);
/// Three curves, one above the other.
pub(crate) const STACK: Picture = Picture(&[
    Piece::Line(&[(2.0, 5.5), (4.5, 5.0), (6.5, 2.5), (8.5, 5.0), (10.5, 5.5), (14.0, 5.5)]),
    Piece::Line(&[(2.0, 9.5), (4.5, 9.0), (6.5, 6.5), (8.5, 9.0), (10.5, 9.5), (14.0, 9.5)]),
    Piece::Line(&[(2.0, 13.5), (4.5, 13.0), (6.5, 10.5), (8.5, 13.0), (10.5, 13.5), (14.0, 13.5)]),
]);
/// An arrow back to the start.
pub(crate) const RESET: Picture = Picture(&[
    Piece::Arc((8.0, 8.5), 5.0, (-0.18, 0.7)),
    Piece::Line(&[(3.3, 3.0), (3.3, 6.6), (6.9, 6.6)]),
]);
/// Four corners.
pub(crate) const FIT: Picture = Picture(&[
    Piece::Line(&[(2.5, 6.0), (2.5, 2.5), (6.0, 2.5)]),
    Piece::Line(&[(10.0, 2.5), (13.5, 2.5), (13.5, 6.0)]),
    Piece::Line(&[(13.5, 10.0), (13.5, 13.5), (10.0, 13.5)]),
    Piece::Line(&[(6.0, 13.5), (2.5, 13.5), (2.5, 10.0)]),
]);
/// A grid.
pub(crate) const FINE_LINES: Picture = Picture(&[
    FRAME,
    Piece::Line(&[(6.2, 2.5), (6.2, 13.5)]),
    Piece::Line(&[(9.8, 2.5), (9.8, 13.5)]),
    Piece::Line(&[(2.5, 6.2), (13.5, 6.2)]),
    Piece::Line(&[(2.5, 9.8), (13.5, 9.8)]),
]);
/// A chart over rows.
pub(crate) const BOTH: Picture = Picture(&[
    FRAME,
    Piece::Line(&[(2.5, 8.5), (13.5, 8.5)]),
    Piece::Line(&[(5.0, 6.5), (7.0, 4.5), (9.0, 6.0), (11.0, 4.0)]),
    Piece::Line(&[(4.5, 11.0), (11.5, 11.0)]),
]);
/// A chart in all of a tile.
pub(crate) const CHART_ALONE: Picture = Picture(&[FRAME, Piece::Line(&[(4.5, 10.5), (7.0, 6.5), (9.0, 9.0), (11.5, 5.0)])]);
/// Rows in all of a tile.
pub(crate) const ROWS_ALONE: Picture = Picture(&[
    FRAME,
    Piece::Line(&[(2.5, 6.2), (13.5, 6.2)]),
    Piece::Line(&[(2.5, 9.8), (13.5, 9.8)]),
    Piece::Line(&[(7.0, 2.5), (7.0, 13.5)]),
]);
/// An arrow out of a tray.
pub(crate) const EXPORT: Picture = Picture(&[
    Piece::Line(&[(8.0, 10.0), (8.0, 2.5)]),
    Piece::Line(&[(5.0, 5.0), (8.0, 2.2), (11.0, 5.0)]),
    Piece::Line(&[(3.0, 9.0), (3.0, 13.5), (13.0, 13.5), (13.0, 9.0)]),
]);
/// A band and a plus.
pub(crate) const ADD_DRAWN: Picture = Picture(&[
    Piece::Line(&[(5.0, 2.5), (5.0, 13.5)]),
    Piece::Line(&[(9.0, 2.5), (9.0, 13.5)]),
    Piece::Line(&[(5.0, 8.0), (9.0, 8.0)]),
    Piece::Line(&[(12.5, 6.0), (12.5, 10.0)]),
    Piece::Line(&[(10.5, 8.0), (14.5, 8.0)]),
]);
/// Two bands.
pub(crate) const DRAWN: Picture = Picture(&[
    Piece::Line(&[(2.5, 3.0), (2.5, 13.0)]),
    Piece::Line(&[(5.5, 3.0), (5.5, 13.0)]),
    Piece::Line(&[(10.0, 3.0), (10.0, 13.0)]),
    Piece::Line(&[(13.5, 3.0), (13.5, 13.0)]),
    Piece::Line(&[(2.5, 8.0), (5.5, 8.0)]),
    Piece::Line(&[(10.0, 8.0), (13.5, 8.0)]),
]);
/// A bin.
pub(crate) const REMOVE: Picture = Picture(&[
    Piece::Line(&[(4.0, 5.5), (12.0, 5.5)]),
    Piece::Line(&[(6.5, 5.5), (6.5, 3.5), (9.5, 3.5), (9.5, 5.5)]),
    Piece::Line(&[(5.0, 5.5), (5.6, 13.5), (10.4, 13.5), (11.0, 5.5)]),
]);
/// An arrow back.
pub(crate) const UNDO: Picture = Picture(&[
    Piece::Line(&[(6.0, 3.0), (3.0, 6.0), (6.0, 9.0)]),
    Piece::Line(&[(3.0, 6.0), (9.5, 6.0)]),
    Piece::Arc((9.5, 9.5), 3.5, (0.0, 0.5)),
    Piece::Line(&[(9.5, 13.0), (6.0, 13.0)]),
]);
/// An arrow forth.
pub(crate) const REDO: Picture = Picture(&[
    Piece::Line(&[(10.0, 3.0), (13.0, 6.0), (10.0, 9.0)]),
    Piece::Line(&[(13.0, 6.0), (6.5, 6.0)]),
    Piece::Arc((6.5, 9.5), 3.5, (0.5, 1.0)),
    Piece::Line(&[(6.5, 13.0), (10.0, 13.0)]),
]);
/// Two curves, one over the other.
pub(crate) const OVERLAY: Picture = Picture(&[
    Piece::Line(&[(2.0, 11.0), (4.5, 9.0), (7.0, 4.0), (9.5, 9.0), (12.0, 11.0), (14.0, 11.0)]),
    Piece::Line(&[(2.0, 13.5), (5.0, 11.5), (8.0, 8.0), (11.0, 11.5), (14.0, 13.5)]),
]);
/// A curve and a minus.
pub(crate) const DIFFERENCE: Picture = Picture(&[
    Piece::Line(&[(2.0, 11.0), (4.5, 9.0), (7.0, 4.0), (9.5, 9.0), (12.0, 11.0), (14.0, 11.0)]),
    Piece::Line(&[(4.0, 13.5), (12.0, 13.5)]),
    Piece::Line(&[(10.5, 4.0), (14.0, 4.0)]),
]);
/// A flag.
pub(crate) const REFERENCE: Picture = Picture(&[Piece::Line(&[
    (4.0, 13.5),
    (4.0, 2.5),
    (12.0, 2.5),
    (10.0, 5.5),
    (12.0, 8.5),
    (4.0, 8.5),
])]);
/// The columns of a table.
pub(crate) const COLUMN: Picture = Picture(&[
    FRAME,
    Piece::Line(&[(6.2, 2.5), (6.2, 13.5)]),
    Piece::Line(&[(9.8, 2.5), (9.8, 13.5)]),
]);
/// An arrow round.
pub(crate) const READ_AGAIN: Picture = Picture(&[
    Piece::Arc((8.0, 8.0), 5.0, (0.3, 1.18)),
    Piece::Line(&[(12.7, 2.8), (12.7, 6.2), (9.3, 6.2)]),
]);
/// Two lines of equal value.
pub(crate) const CONTOURS: Picture = Picture(&[Piece::Ring((8.0, 8.0), 5.5), Piece::Ring((8.0, 8.0), 2.5)]);
/// A line through a tile.
pub(crate) const CUT: Picture = Picture(&[FRAME, Piece::Line(&[(1.0, 8.0), (15.0, 8.0)])]);
/// The two ways of a cut.
pub(crate) const CUT_ALONG: Picture = Picture(&[
    Piece::Line(&[(3.0, 8.0), (13.0, 8.0)]),
    Piece::Line(&[(10.5, 5.5), (13.0, 8.0), (10.5, 10.5)]),
    Piece::Line(&[(8.0, 3.0), (8.0, 13.0)]),
]);
