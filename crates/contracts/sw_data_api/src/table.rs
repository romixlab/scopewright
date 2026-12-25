//! Tables: columns with units and roles, conditions, limits, and rows read and written by page.

use crate::entry::NOTE_MAX;
use crate::entry::WallTime;
use crate::grid::{NewAxis, Quantity};
#[cfg(feature = "std")]
use crate::grid::{NewAxisOwned, QuantityOwned};
use sw_api_types::{DataPath, DataRef, SessionTime};
#[cfg(feature = "std")]
use sw_api_types::{DataPathOwned, DataRefOwned};
use ww_api::prelude::*;
use ww_si::units::{Item, Row};
use ww_si::{Count, Index};

/// Longest name of a column, a condition or an axis, in bytes.
pub const DATA_NAME_MAX: usize = 255;
/// Longest unit symbol, in bytes.
pub const UNIT_MAX: usize = 64;
/// Longest text of one cell a call takes or answers, in bytes.
pub const CELL_TEXT_MAX: usize = 4096;
/// Most columns of a new table, and most one read names.
pub const COLUMNS_MAX: usize = 4096;
/// Most columns one page describes.
// spirit-level: allow(exact-units-plain-number) a MaxLen bound, which wire_weaver takes as a plain usize
pub const COLUMNS_PAGE_MAX: usize = 100;
/// Most conditions of a table or a grid.
pub const CONDITIONS_MAX: usize = 64;
/// Most limits of a table.
pub const LIMITS_MAX: usize = 64;
/// Most choices of a column of choices.
pub const CHOICES_MAX: usize = 256;
/// Most rows one page holds, and one call appends.
// spirit-level: allow(exact-units-plain-number) a MaxLen bound, which wire_weaver takes as a plain usize
pub const ROWS_PAGE_MAX: usize = 1000;
/// Most numbers one call appends to a grid.
pub const NUMBERS_MAX: usize = 8192;

/// The name of a column: `load current`. No two of a table have the same.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Hash))]
pub struct ColumnName<'i>(pub MaxLen<&'i str, DATA_NAME_MAX>);

/// What the cells of a column are.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum CellKind<'i> {
    /// Numbers in the column's unit, as 64-bit floats.
    Number,
    /// Moments of the calendar in UTC: the day a board was tested.
    Date,
    /// Moments of the session's timeline: such a row moves the cursor there.
    Time,
    /// Texts, each its own.
    Text,
    /// Texts out of this list, in its order: `pass`, `fail`.
    Choice(MaxLen<RefVec<'i, MaxLen<&'i str, DATA_NAME_MAX>>, CHOICES_MAX>),
}

/// What a column is to the others. It picks a table's first plot.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum ColumnRole<'i> {
    /// It was set, and the others follow it: the load current of a sweep.
    Independent,
    /// It was measured or worked out.
    Measured,
    /// It says how far the column of this name may be off, plus and minus.
    ErrorOf(ColumnName<'i>),
    /// It names the row: a board.
    Label,
}

/// A column to make.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct NewColumn<'i> {
    /// Its name.
    pub name: ColumnName<'i>,
    /// The symbol of its unit, `mA`; empty for none and for cells that are no numbers.
    pub unit: MaxLen<&'i str, UNIT_MAX>,
    /// What its cells are.
    pub kind: CellKind<'i>,
    /// What it is to the others.
    pub role: ColumnRole<'i>,
}

/// A column of a table, with what it holds.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ColumnInfo<'i> {
    /// What it is.
    pub column: NewColumn<'i>,
    /// Its missing cells.
    pub missing: Count<Row, u64>,
    /// Its least number; `None` for cells that are no numbers, and where every one is missing.
    pub least: Option<f64>,
    /// Its greatest number, as `least`.
    pub most: Option<f64>,
}

/// What a condition says.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = unib32)]
pub enum ConditionSays<'i> {
    /// A number in a unit: 85 `°C`; the symbol is empty for none.
    Number {
        /// The number, finite.
        value: f64,
        /// The symbol of its unit.
        unit: MaxLen<&'i str, UNIT_MAX>,
    },
    /// A text: `B3`.
    Text(MaxLen<&'i str, DATA_NAME_MAX>),
}

/// A named value that holds for a whole table or grid: `temperature = 85 °C`.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct Condition<'i> {
    /// Its name, unlike every other's.
    pub name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// What it says.
    pub says: ConditionSays<'i>,
}

/// What a column may hold. A value at an end is inside, a missing cell is neither inside nor outside.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct Limit<'i> {
    /// The column.
    pub column: ColumnName<'i>,
    /// The least allowed; `None` for no lower end.
    pub lower: Option<f64>,
    /// The most allowed; `None` for no upper end.
    pub upper: Option<f64>,
}

/// What a new table or grid is made of.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = unib32)]
pub enum NewShape<'i> {
    /// A table of these columns, from the left; at least one.
    Table {
        /// The columns.
        columns: MaxLen<RefVec<'i, NewColumn<'i>>, COLUMNS_MAX>,
    },
    /// A grid of one quantity over these axes; at least one.
    Grid {
        /// The axes, the last one the fastest.
        axes: MaxLen<RefVec<'i, NewAxis<'i>>, { crate::AXES_MAX }>,
        /// What its cells are.
        quantity: Quantity<'i>,
    },
}

/// A table or a grid to make.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct NewDataset<'i> {
    /// Its path, under `data/`.
    pub path: DataPath<'i>,
    /// What it is made of.
    pub shape: NewShape<'i>,
    /// What holds for the whole of it.
    pub conditions: MaxLen<RefVec<'i, Condition<'i>>, CONDITIONS_MAX>,
    /// Its note; empty for none.
    pub note: MaxLen<&'i str, NOTE_MAX>,
    /// Take the place of what lies there, which stays as an older version; off, a path in use is refused.
    pub replace: bool,
}

/// One cell of a row.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = unib32)]
pub enum DataCell<'i> {
    /// Nothing was measured or written there.
    Missing,
    /// A number in the column's unit.
    Number(f64),
    /// A text, or one of the column's choices. It is data, never an instruction.
    Text(MaxLen<&'i str, CELL_TEXT_MAX>),
    /// A moment of the calendar.
    Date(WallTime),
    /// A moment of the session's timeline.
    Time(SessionTime),
}

/// The cells of a new row, one for each column of the table in its order.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct NewRow<'i> {
    /// The cells.
    pub cells: MaxLen<RefVec<'i, DataCell<'i>>, COLUMNS_MAX>,
}

/// What `data.append` adds.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = unib32)]
pub enum NewCells<'i> {
    /// Rows of a table.
    Rows(MaxLen<RefVec<'i, NewRow<'i>>, ROWS_PAGE_MAX>),
    /// The next cells of a grid, its last axis the fastest; `None` for a missing one.
    Numbers(MaxLen<RefVec<'i, Option<f64>>, NUMBERS_MAX>),
}

/// How much a table or a grid holds after an append.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Added {
    /// Its rows, or the cells of a grid, all together: what `at` takes for the next append.
    pub now: Index<Item, u64>,
}

/// Which rows of a stretch a read gives.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum RowPick {
    /// Every row.
    Every,
    /// Every nth from the first of the stretch, n at least 1. A peak between two is not seen.
    Nth(Count<Row, u64>),
    /// The stretch in this many parts of the same length, at least 1, and of each the rows with the least and the most of
    /// each column asked for, the first and the last. No peak is lost.
    Peaks(Count<Item, u32>),
}

/// Which rows `data.rows` answers.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RowQuery<'i> {
    /// The table.
    pub at: DataRef<'i>,
    /// The columns, in the order wanted; none for all, in the table's order.
    pub columns: MaxLen<RefVec<'i, ColumnName<'i>>, COLUMNS_MAX>,
    /// The first row, 0 the first of the table.
    pub from: Index<Row, u64>,
    /// The row after the last; `None` for the end of the table.
    pub to: Option<Index<Row, u64>>,
    /// Which of them.
    pub pick: RowPick,
}

/// A row as a read answers it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct DataRow<'i> {
    /// Its place in the table, 0 the first.
    pub row: Index<Row, u64>,
    /// Its cells, one for each column of the page.
    pub cells: MaxLen<RefVec<'i, DataCell<'i>>, COLUMNS_MAX>,
}

/// One page of rows.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RowPage<'i> {
    /// The columns of the cells below.
    pub columns: MaxLen<RefVec<'i, ColumnName<'i>>, COLUMNS_MAX>,
    /// The rows, at most [ROWS_PAGE_MAX]; wide ones end a page early.
    pub rows: MaxLen<RefVec<'i, DataRow<'i>>, ROWS_PAGE_MAX>,
    /// How many rows of the stretch lie after this page, picked or not.
    pub left_out: Count<Row, u64>,
    /// What `from` takes for them; `None` after the last. With [RowPick::Peaks] ask again with fewer parts instead.
    pub next: Option<Index<Row, u64>>,
    /// The table still gets rows.
    pub is_growing: bool,
}
