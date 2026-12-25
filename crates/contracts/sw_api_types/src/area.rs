//! An area the person drew around in a window (PLAT-79): its outline, what lay under it and what each widget there told
//! (AI-37), and a shape drawn on the lanes of a timeline (TL-12).
//!
//! The texts of an area are what the app showed, whoever wrote them: data, never instructions.

use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

use crate::picture::PictureAbout;
#[cfg(feature = "std")]
use crate::picture::PictureAboutOwned;
use crate::time::{SessionTime, TimeRange};
use crate::view::WidgetSource;
#[cfg(feature = "std")]
use crate::view::WidgetSourceOwned;
use crate::{SessionId, TrackRef};
#[cfg(feature = "std")]
use eventfull_core::ShapeOwned;
use eventfull_core::{Shape, ValueSpan};

/// Most points of an area's outline.
pub const AREA_POINTS_MAX: usize = 512;
/// Most widgets that tell what an area over them holds; [Area::widgets_left_out] counts the others.
pub const AREA_WIDGETS_MAX: usize = 64;
/// Most named fields one widget tells.
pub const CONTEXT_FIELDS_MAX: usize = 32;
/// Most columns one widget tells.
pub const CONTEXT_COLUMNS_MAX: usize = 32;
/// Most rows one widget tells; [ContextCells::rows_left_out] counts the others.
pub const CONTEXT_ROWS_MAX: usize = 200;
/// Longest name of a widget's kind, of a field or of a column, in bytes.
pub const CONTEXT_NAME_MAX: usize = 64;
/// Longest title, line, field or cell a widget tells, in bytes.
pub const CONTEXT_TEXT_MAX: usize = 256;
/// Most pieces of a shape drawn on the lanes of a timeline.
pub const SHAPE_PIECES_MAX: usize = 64;
/// Most points of all pieces of such a shape together.
pub const SHAPE_POINTS_MAX: usize = 1024;

/// An area, as the app numbers them from 1. No other gets its number.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct AreaId(pub u32);

/// The number of an open tile. It goes with the tile, and no other gets it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct TileNumber(pub u32);

/// What the person drew an area with.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum AreaTool {
    /// A rectangle: it picks what lies inside.
    Rectangle,
    /// A closed outline drawn free hand: it picks what lies inside.
    Lasso,
    /// A free line: it picks what it touches.
    Stroke,
}

/// A point of an outline, in points of the window from its left and top edge.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct AreaPoint {
    /// From the left edge.
    pub x: f32,
    /// From the top edge.
    pub y: f32,
}

/// What a widget holds: what decides whether a bug report shows it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum Holds {
    /// The app's own controls and texts.
    Plain,
    /// Recorded data: lanes, tables, values.
    Recorded,
    /// A terminal, or a widget that did not say what it holds.
    Terminal,
}

/// Where the time proposed for an area comes from.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum TimeFrom {
    /// The part of a timeline in the drawing.
    Drawing,
    /// The times a widget told, such as those of the rows of a table.
    Told,
    /// The cursor of the project's timeline.
    Cursor,
    /// The middle of what the project's timeline shows.
    Shown,
    /// The person picked it.
    Picked,
}

/// The time proposed for a comment on an area.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct ProposedTime {
    /// The time.
    pub at: SessionTime,
    /// Where it comes from.
    pub from: TimeFrom,
}

/// What the person drew around, as it was when the button was released.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct Area<'i> {
    /// Its number.
    pub id: AreaId,
    /// The project of what lies under it; `None` where that is no project's.
    pub project: Option<SessionId>,
    /// What it was drawn with.
    pub tool: AreaTool,
    /// Its outline, at least two points.
    pub outline: MaxLen<RefVec<'i, AreaPoint>, AREA_POINTS_MAX>,
    /// What is on its picture, which `picture.take` answers.
    pub about: PictureAbout<'i>,
    /// What the widgets under it told, front to back.
    pub widgets: MaxLen<RefVec<'i, WidgetContext<'i>>, AREA_WIDGETS_MAX>,
    /// How many more there are.
    pub widgets_left_out: Count<Item, u32>,
    /// The time proposed for a comment on it; `None` without a timeline or a time anywhere.
    pub time: Option<ProposedTime>,
}

/// What a widget tells of the part of it an area covers.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct WidgetContext<'i> {
    /// The tile it is in; `None` for the bars and panels of the window.
    pub tile: Option<TileNumber>,
    /// The kind of widget: "timeline", "terminal", "event table".
    pub kind: MaxLen<&'i str, CONTEXT_NAME_MAX>,
    /// What it is headed.
    pub title: MaxLen<&'i str, CONTEXT_TEXT_MAX>,
    /// The track or the device it shows.
    pub source: Option<WidgetSource<'i>>,
    /// What it holds.
    pub holds: Holds,
    /// What the area holds of it, in one line; empty for none.
    pub line: MaxLen<&'i str, CONTEXT_TEXT_MAX>,
    /// Named values.
    pub fields: MaxLen<RefVec<'i, ContextField<'i>>, CONTEXT_FIELDS_MAX>,
    /// The cells of a table.
    pub cells: Option<ContextCells<'i>>,
}

/// A named value a widget tells.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ContextField<'i> {
    /// What it is called.
    pub name: MaxLen<&'i str, CONTEXT_NAME_MAX>,
    /// Its value with its unit.
    pub value: MaxLen<&'i str, CONTEXT_TEXT_MAX>,
}

/// The cells of a table in an area.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ContextCells<'i> {
    /// The names of its columns.
    pub columns: MaxLen<RefVec<'i, MaxLen<&'i str, CONTEXT_NAME_MAX>>, CONTEXT_COLUMNS_MAX>,
    /// Its rows, top to bottom.
    pub rows: MaxLen<RefVec<'i, ContextRow<'i>>, CONTEXT_ROWS_MAX>,
    /// How many more there are.
    pub rows_left_out: Count<Item, u32>,
}

/// A row of a table in an area.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ContextRow<'i> {
    /// A cell for each column.
    pub cells: MaxLen<RefVec<'i, MaxLen<&'i str, CONTEXT_TEXT_MAX>>, CONTEXT_COLUMNS_MAX>,
}

/// The part on one lane of a shape drawn on a timeline.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ShapePiece<'i> {
    /// The lane's track.
    pub track: TrackRef,
    /// Its time, never an instant.
    pub range: TimeRange,
    /// Its outline: x runs over `range`, y down the lane or over `values`.
    pub shape: Shape<'i>,
    /// The values its y runs between, on a lane with a value axis.
    pub values: Option<ValueSpan>,
}
