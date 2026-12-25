//! The shared view: selection, cursors and visible range.

use ww_api::prelude::*;

use crate::data::DataRef;
#[cfg(feature = "std")]
use crate::data::DataRefOwned;
#[cfg(feature = "std")]
use crate::ids::SourceRefOwned;
use crate::ids::{SourceRef, TrackPair, TrackRef};
use crate::time::{SessionTime, TimeRange};
use eventfull_core::ItemRef;

/// Most items a selection holds.
pub const SELECTION_MAX: usize = 256;
/// Most tracks a selection or a view shows.
pub const TRACKS_SHOWN_MAX: usize = 64;
/// Longest layout name, in bytes.
pub const LAYOUT_NAME_MAX: usize = 64;
/// Longest widget kind, in bytes.
pub const WIDGET_KIND_MAX: usize = 32;

/// The selected items, time range and tracks.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Selection<'i> {
    /// The selected items, at most [SELECTION_MAX].
    pub items: MaxLen<RefVec<'i, ItemRef>, SELECTION_MAX>,
    /// The selected time range.
    pub range: Option<TimeRange>,
    /// The selected tracks, at most [TRACKS_SHOWN_MAX].
    pub tracks: MaxLen<RefVec<'i, TrackRef>, TRACKS_SHOWN_MAX>,
}

/// One of the view's cursors.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum CursorId {
    /// Where playback and the live edge stand.
    Playhead,
    /// The first measurement cursor.
    A,
    /// The second measurement cursor.
    B,
}

/// Where the view's cursors stand; `None` for a cursor not placed.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Cursors {
    /// The playhead.
    pub playhead: Option<SessionTime>,
    /// Cursor A.
    pub a: Option<SessionTime>,
    /// Cursor B.
    pub b: Option<SessionTime>,
}

/// The time range and tracks the view shows.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct VisibleRange<'i> {
    /// The time range shown.
    pub range: TimeRange,
    /// The tracks shown, top to bottom, at most [TRACKS_SHOWN_MAX].
    pub tracks: MaxLen<RefVec<'i, TrackRef>, TRACKS_SHOWN_MAX>,
}

/// What a widget of the layout is bound to.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum WidgetSource<'i> {
    /// A source of a device or tape: a UART's terminal, a device's API.
    Device(SourceRef<'i>),
    /// A track of the session: the table or the histogram of its events (TL-20).
    Track(TrackRef),
    /// Two series tracks on one clock: the XY view of one against the other (TL-262).
    Pair(TrackPair),
    /// Data without a place in time: a table's rows or plot, a picture, a text (DATA-1). One in the project is of the
    /// project whose window shows the widget.
    Data(DataRef<'i>),
}

/// A widget of the layout.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct WidgetRef<'i> {
    /// The kind of widget: "timeline", "terminal", "inspector".
    pub kind: MaxLen<&'i str, WIDGET_KIND_MAX>,
    /// What it is bound to.
    pub source: Option<WidgetSource<'i>>,
    /// Which of the widgets of this kind and source, from 0.
    pub instance: u16,
}

/// Longest title of a tile, in bytes.
pub const TILE_TITLE_MAX: usize = 96;

/// The number of an open tile of the app's windows. It goes with the tile, also to another window, and no other gets it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct TileNumber(pub u32);

/// The whole shared view of a session.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ViewState<'i> {
    /// What is selected.
    pub selection: Selection<'i>,
    /// Where the cursors stand.
    pub cursors: Cursors,
    /// What the view shows.
    pub visible: VisibleRange<'i>,
    /// The name of the layout loaded.
    pub layout: Option<MaxLen<&'i str, LAYOUT_NAME_MAX>>,
    /// The widget with keyboard focus.
    pub focus: Option<WidgetRef<'i>>,
}
