//! Layout commands: list, load, save and share layouts, open and close widgets.
//!
//! [LayoutsApi] is the `layouts` area of the command API root (`sw_api`). `sw_layouts` does the work. The app
//! never loads a layout by itself; `load` is a person's or an agent's command.
#![cfg_attr(not(feature = "std"), no_std)]

pub mod lanes;
pub mod text;
pub mod tiles;
pub mod xy;

#[cfg(feature = "std")]
use sw_api_types::WidgetRefOwned;
use sw_api_types::{LAYOUT_NAME_MAX, LimitError, LookupError, TileNumber, TrackPair, TrackRef, WIDGET_KIND_MAX, WidgetRef, WidgetSource};
use ww_api::prelude::*;
use ww_si::Percent;

pub use lanes::*;
pub use text::*;
pub use tiles::*;
pub use xy::*;

/// Most layouts listed.
pub const LAYOUTS_MAX: usize = 128;
/// Longest layout file path, in bytes.
pub const LAYOUT_PATH_MAX: usize = 1024;
/// Most widgets in one layout.
pub const LAYOUT_WIDGETS_MAX: usize = 256;

/// Commands on the layouts of the app and the widgets of the current one.
#[ww_trait(local = "Layouts")]
pub trait LayoutsApi {
    /// The saved layouts, at most [LAYOUTS_MAX].
    #[effect(read)]
    fn list() -> Result<MaxLen<RefVec<'i, LayoutInfo<'i>>, LAYOUTS_MAX>, LayoutError>;

    /// The layout loaded now.
    #[effect(read)]
    fn current() -> Result<LayoutInfo<'i>, LayoutError>;

    /// Loads a saved layout: its widgets, its arrangement, and its roles with their pins.
    #[effect(edit)]
    fn load(name: MaxLen<&'i str, LAYOUT_NAME_MAX>) -> Result<(), LayoutError>;

    /// Saves the current layout, with the roles a person named or pinned, under a new name; refuses a name in use.
    #[effect(persist)]
    fn save(name: MaxLen<&'i str, LAYOUT_NAME_MAX>) -> Result<(), LayoutError>;

    /// Saves the current layout over a saved one.
    #[effect(persist, destructive)]
    fn replace(name: MaxLen<&'i str, LAYOUT_NAME_MAX>) -> Result<(), LayoutError>;

    /// Renames a saved layout.
    #[effect(persist)]
    fn rename(name: MaxLen<&'i str, LAYOUT_NAME_MAX>, to: MaxLen<&'i str, LAYOUT_NAME_MAX>) -> Result<(), LayoutError>;

    /// Deletes a saved layout.
    #[effect(persist, destructive)]
    fn delete(name: MaxLen<&'i str, LAYOUT_NAME_MAX>) -> Result<(), LayoutError>;

    /// Writes a saved layout to a file.
    #[effect(persist)]
    fn export(name: MaxLen<&'i str, LAYOUT_NAME_MAX>, path: MaxLen<&'i str, LAYOUT_PATH_MAX>) -> Result<(), LayoutError>;

    /// Reads a layout file into the saved layouts.
    #[effect(persist)]
    fn import(path: MaxLen<&'i str, LAYOUT_PATH_MAX>) -> Result<LayoutInfo<'i>, LayoutError>;

    /// Opens a widget in the current layout, bound to a source of a device or to a track of the session, at `place` of
    /// the tile `at`, over `share` of its room: 5 to 95 %, 45 % when left out. Without `at` that is the caller's own tile.
    /// Without a `place` an agent that runs in a tile, or a caller that names one, gets it beside that tile, any other
    /// caller as a tab.
    #[effect(edit)]
    fn open_widget(
        kind: MaxLen<&'i str, WIDGET_KIND_MAX>,
        source: Option<WidgetSource<'i>>,
        place: Option<WidgetPlace>,
        at: Option<TileNumber>,
        share: Option<Percent<u8>>,
    ) -> Result<OpenedWidget<'i>, LayoutError>;

    /// Brings a widget of the current layout to the front, on its page and in its window, and lights it up for a moment.
    /// Without such a widget: [LayoutError::UnknownWidget].
    #[effect(edit)]
    fn reveal(widget: WidgetRef<'i>) -> Result<(), LayoutError>;

    /// Closes a widget of the current layout, and its tile. An agent or a script closes those of the project the call is for
    /// alone.
    #[effect(edit)]
    fn close_widget(widget: WidgetRef<'i>) -> Result<(), LayoutError>;

    /// The widgets of the current layout in the order they opened, at most [LAYOUT_WIDGETS_MAX]: the app shows
    /// each.
    #[effect(read)]
    fn widgets() -> Result<MaxLen<RefVec<'i, WidgetRef<'i>>, LAYOUT_WIDGETS_MAX>, LayoutError>;

    /// Draws the open XY views of `pair` as `tube` does: as a line, or as the light of a CRT, which then glows as long
    /// as that tube's phosphor did. Without an open view of the pair: [LayoutError::UnknownWidget].
    #[effect(edit)]
    fn set_xy_tube(pair: TrackPair, tube: XyTube) -> Result<(), LayoutError>;

    /// Draws `grid` under the path of the open XY views of `pair`, `strength` strong: 0 % hides it, more than 100 % is
    /// refused. Without an open view of the pair: [LayoutError::UnknownWidget].
    #[effect(edit)]
    fn set_xy_grid(pair: TrackPair, grid: XyGrid, strength: Percent<u8>) -> Result<(), LayoutError>;

    /// Draws the open XY views of `pair` on `screen`, under `glass` of a real one: rounded and darker corners, and the
    /// beam's light spread around it. 0 % is flat, more than 100 % is refused. Without an open view of the pair:
    /// [LayoutError::UnknownWidget].
    #[effect(edit)]
    fn set_xy_screen(pair: TrackPair, screen: XyScreen, glass: Percent<u8>) -> Result<(), LayoutError>;

    /// Shows or hides the outline of the timeline's selection on the path of the open XY views of `pair`; the selection
    /// itself stays. Without an open view of the pair: [LayoutError::UnknownWidget].
    #[effect(edit)]
    fn set_xy_selection(pair: TrackPair, shown: bool) -> Result<(), LayoutError>;

    /// The small lanes of the open panels, each a value of a device over the last seconds, with its newest value: at most
    /// [PANEL_LANES_MAX].
    #[effect(read)]
    fn panel_lanes() -> Result<MaxLen<RefVec<'i, PanelLane<'i>>, PANEL_LANES_MAX>, LayoutError>;

    /// Shows the small lane `lane` of the panel in `tile` as `look` says; its panel keeps that with the layout. A tile
    /// without such a lane: [LayoutError::UnknownPanelLane].
    #[effect(edit)]
    fn set_panel_lane(tile: TileNumber, lane: MaxLen<&'i str, PANEL_LANE_NAME_MAX>, look: PanelLaneLook) -> Result<(), LayoutError>;

    /// The tiles of the app's windows: where each is, and to move and resize them.
    ww_impl!(tiles: TilesApi);

    /// The layout of now as one text.
    ww_impl!(text: LayoutTextApi);
}

/// Where a tile goes, seen from another one; for a widget opened by a caller without a tile, from all of them.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = u4
)]
pub enum WidgetPlace {
    /// Right of it.
    Beside,
    /// Under it.
    Below,
    /// In a tab in front of it.
    Tab,
    /// Left of it.
    Left,
    /// Over it.
    Above,
}

/// A widget just opened.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct OpenedWidget<'i> {
    /// The widget, to reveal or close it.
    pub widget: WidgetRef<'i>,
    /// Its tile, for `picture.take` and `layouts.tiles`; `None` for a person's call, without an app, or while the app has not
    /// drawn it.
    pub tile: Option<TileNumber>,
}

/// A layout.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct LayoutInfo<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, LAYOUT_NAME_MAX>,
    /// It is the one loaded now.
    pub current: bool,
    /// The loaded layout has changes not saved.
    pub unsaved: bool,
}

/// Why a layout command failed.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum LayoutError {
    /// {lookup}
    Lookup {
        /// What was not found.
        lookup: LookupError,
    },
    /// {limit}
    Limit {
        /// The limit passed.
        limit: LimitError,
    },
    /// No layout of that name.
    UnknownLayout,
    /// A layout of that name exists.
    Exists,
    /// No widget of that kind.
    UnknownWidgetKind,
    /// No such widget in the current layout.
    UnknownWidget,
    /// The file could not be read or written.
    Io,
    /// The file is not a Scopewright layout.
    NotALayout,
    /// The path lies outside the folders the caller may use.
    PathRefused,
    /// No open tile of the project the call is for has the number of `at`; `layouts.tiles.get` lists them.
    UnknownTile,
    /// The tile floats or is alone in its window: nothing opens at it.
    TakesNoOther,
    /// The view draws a series of samples, and the track holds none. A script makes a series with `capture.create_tracks`, kind Series, and fills it with `capture.append_samples`.
    NoSamples {
        /// The track.
        track: TrackRef,
    },
    /// The view shows events, and the track holds samples: open the Spectrum or the XY view of it.
    NoEvents {
        /// The track.
        track: TrackRef,
    },
    /// The track has {channels} channels, counted from 0, and not the one asked for.
    NoChannel {
        /// The track.
        track: TrackRef,
        /// How many channels it has.
        channels: u32,
    },
    /// No open panel in that tile has a small lane of that name; `layouts.panel_lanes` lists them.
    UnknownPanelLane,
    /// The app keeps live values for about 2 min. Record them to see more.
    PanelLaneSpan,
}
ww_api::api_error!(LayoutError);

/// `Layouts`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::LayoutsApi, local_trait = "Layouts");
}
#[cfg(feature = "local")]
pub use local::{Layouts, LayoutsDyn};
