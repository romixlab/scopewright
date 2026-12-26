//! What a step made of the tables of a try.

#[cfg(feature = "std")]
use super::StepRefOwned;
use super::{STEP_SENTENCE_MAX, StepKind, StepRef, TRY_COLUMNS_MAX, TRY_FOUND_MAX, TRY_KEPT_MAX, TRY_ROWS_SHOWN_MAX, TRY_TABLES_MAX};
use crate::entry::WallTime;
use crate::table::{DATA_NAME_MAX, UNIT_MAX};
use ww_api::prelude::*;
use ww_si::units::{Item, Row};
use ww_si::{Count, Index, Ppm};

/// A column by its table and its place there, 0 the first.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct ColumnPlace {
    /// The table: of those that went in, or of those that came out, as the field that holds this says.
    pub table: Index<Item, u16>,
    /// The column of all that went in from that table, or of all that came out in it.
    pub column: Index<Item, u16>,
}

/// What a column that came out is to one that went in.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum TryRelation {
    /// A result of its own.
    New,
    /// The result in the place of that one.
    Replaces(ColumnPlace),
    /// A part the step took away from that one.
    TakenFrom(ColumnPlace),
    /// It lies over that one, in its unit: a fitted curve.
    Over(ColumnPlace),
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A column that came out.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TryColumnMade<'i> {
    /// What the step calls it.
    pub says_name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// The unit of its numbers; empty for none.
    pub says_unit: MaxLen<&'i str, UNIT_MAX>,
    /// What its cells are.
    pub kind: StepKind,
    /// What it is to a column that went in.
    pub is: TryRelation,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A cell that came out.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = unib32)]
pub enum TryCell<'i> {
    /// Nothing there.
    Missing,
    /// A number in the column's unit.
    Number(f64),
    /// A text of the step or of the table that went in, cut where it is long.
    Says(MaxLen<&'i str, DATA_NAME_MAX>),
    /// A moment of the calendar.
    Date(WallTime),
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A row that came out.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TryRow<'i> {
    /// Its cells, one for each column shown.
    pub cells: MaxLen<RefVec<'i, TryCell<'i>>, TRY_COLUMNS_MAX>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A table that came out.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TryTableMade<'i> {
    /// What the step calls it.
    pub says_name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// The table that went in whose rows it has, row for row; `None`: rows of its own.
    pub rows_of: Option<Index<Item, u16>>,
    /// Its columns.
    pub columns: MaxLen<RefVec<'i, TryColumnMade<'i>>, TRY_COLUMNS_MAX>,
    /// How many more columns it has.
    pub columns_left_out: Count<Item, u32>,
    /// Its first rows.
    pub rows: MaxLen<RefVec<'i, TryRow<'i>>, TRY_ROWS_SHOWN_MAX>,
    /// How many more rows it has.
    pub rows_left_out: Count<Row, u64>,
}

/// A number with its error.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct TryMeasure {
    /// The number.
    pub value: f64,
    /// One standard deviation; `None` for none.
    pub error: Option<f64>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A band a step found: a peak with its width.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TryBand<'i> {
    /// Its name; empty for none.
    pub says_name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// The column it is a band of, among those that went in.
    pub of: ColumnPlace,
    /// Where its middle is, in the unit of the column across.
    pub place: TryMeasure,
    /// Its full width at half its height, in the same unit.
    pub width: TryMeasure,
    /// Its height, in the unit of the column it is of.
    pub height: TryMeasure,
    /// Its area, in the product of both units.
    pub area: TryMeasure,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A place or a stretch a step found: a spike.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TryMark<'i> {
    /// What it is.
    pub says_name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// The column across it lies on, among those that went in.
    pub across: ColumnPlace,
    /// Where it is or begins, in the unit of that column.
    pub from: f64,
    /// Where it ends; `None` for a place.
    pub to: Option<f64>,
}

/// What a figure or a note is about.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum TryPlace {
    /// All of it.
    All,
    /// A table that came out, 0 the first.
    Table(Index<Item, u16>),
    /// A column that came out.
    Column(ColumnPlace),
    /// A band, 0 the first.
    Band(Index<Item, u16>),
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A single number with a name.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TryFigure<'i> {
    /// Its name.
    pub says_name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// Its unit; empty for none.
    pub says_unit: MaxLen<&'i str, UNIT_MAX>,
    /// What it is about.
    pub about: TryPlace,
    /// The number.
    pub number: TryMeasure,
}

/// How serious a note is.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum TryLevel {
    /// Worth knowing.
    Told,
    /// The numbers are there, and need a look before anyone relies on them.
    Doubtful,
    /// What was asked for could not be done there. The rest holds.
    Failed,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// The greatest a number can be that was looked for and did not show. The number is not known: it is no figure of 0.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TryLimit<'i> {
    /// The name of the number.
    pub says_name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// Its unit; empty for none.
    pub says_unit: MaxLen<&'i str, UNIT_MAX>,
    /// What it is about.
    pub about: TryPlace,
    /// The number is at most this.
    pub at_most: f64,
    /// The chance that this is so.
    pub confidence: Ppm<u32>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A sentence of the step on its result.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TryNote<'i> {
    /// How serious it is.
    pub level: TryLevel,
    /// What it is about.
    pub about: TryPlace,
    /// The sentence.
    pub says_text: MaxLen<&'i str, STEP_SENTENCE_MAX>,
}

/// How much of what a try found is not in its answer.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct TryLeftOut {
    /// Notes.
    pub notes: Count<Item, u32>,
    /// Figures.
    pub figures: Count<Item, u32>,
    /// Limits.
    pub limits: Count<Item, u32>,
    /// Bands.
    pub bands: Count<Item, u32>,
    /// Marks.
    pub marks: Count<Item, u32>,
    /// Tables.
    pub tables: Count<Item, u32>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// What a step made of the tables of a try.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TryResult<'i> {
    /// The step.
    pub step: StepRef<'i>,
    /// What is kept of it in the project: nothing.
    pub kept: MaxLen<&'i str, TRY_KEPT_MAX>,
    /// What the step says of its result.
    pub notes: MaxLen<RefVec<'i, TryNote<'i>>, TRY_FOUND_MAX>,
    /// The numbers it found.
    pub figures: MaxLen<RefVec<'i, TryFigure<'i>>, TRY_FOUND_MAX>,
    /// What it looked for and did not find, with the greatest it can be.
    pub limits: MaxLen<RefVec<'i, TryLimit<'i>>, TRY_FOUND_MAX>,
    /// The bands it found.
    pub bands: MaxLen<RefVec<'i, TryBand<'i>>, TRY_FOUND_MAX>,
    /// The places it found.
    pub marks: MaxLen<RefVec<'i, TryMark<'i>>, TRY_FOUND_MAX>,
    /// The tables that came out.
    pub tables: MaxLen<RefVec<'i, TryTableMade<'i>>, TRY_TABLES_MAX>,
    /// What this answer leaves out.
    pub left_out: TryLeftOut,
}
