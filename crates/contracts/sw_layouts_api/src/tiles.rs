//! `layouts.tiles`: where the tiles of the app's windows are, and to arrange them (PLAT-9, AI-28).
//!
//! A window holds splits, a split holds splits and tabs, and a tab holds a tile. An arrangement is checked first and
//! shown as one change or not at all. The person can undo what an agent arranged, and is asked first where it closes,
//! covers or takes away a tile that is not the agent's to see.

#[cfg(feature = "std")]
use sw_api_types::WidgetRefOwned;
use sw_api_types::{SessionId, TILE_TITLE_MAX, TileNumber, WidgetRef};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Index, Percent};

use crate::WidgetPlace;

/// Most nodes listed.
pub const TILE_NODES_MAX: usize = 1024;
/// Most steps of one arrangement.
pub const TILE_STEPS_MAX: usize = 64;
/// Most tiles whose shares one step sets.
pub const TILE_SHARES_MAX: usize = 32;
/// The smallest share of a split a tile is given, in percent.
pub const TILE_SHARE_MIN: Percent<u8> = Percent::new(5);
/// The share of its window an enlarged tile takes of each split around it.
pub const TILE_ENLARGED: Percent<u8> = Percent::new(80);
/// Longest name of a page, in bytes.
pub const TILE_PAGE_MAX: usize = 32;

/// Commands on the tiles of the app's windows.
#[ww_trait(local = "Tiles")]
pub trait TilesApi {
    /// The windows with their splits, tabs and tiles, each node after the one it is in, at most [TILE_NODES_MAX].
    #[effect(read)]
    fn get() -> Result<MaxLen<RefVec<'i, TileNode<'i>>, TILE_NODES_MAX>, TilesError>;

    /// Does `steps` in their order as one change of the screen, or none of them. All name tiles of one project and page.
    /// Waits a moment while the person drags a tile or types in one that would move. An agent's change shows the person a
    /// notice with Undo.
    #[effect(edit)]
    fn arrange(steps: MaxLen<RefVec<'i, TileStep<'i>>, TILE_STEPS_MAX>) -> Result<(), TilesError>;

    /// Puts the tiles back as they were before an agent arranged them last; changes it made in a row go together. The person
    /// takes back any agent's, an agent its own in its project, while nobody changed the tiles since.
    #[effect(edit)]
    fn undo() -> Result<(), TilesError>;
}

/// A window, a split, tabs or a tile.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TileNode<'i> {
    /// Which node of the list it is in, from 0; `None` for a window.
    pub within: Option<Index<Item, u16>>,
    /// Its share of the split it is in; 100 % in no split.
    pub share: Percent<u8>,
    /// What it is.
    pub is: TileNodeIs<'i>,
}

/// What a node of the arrangement is.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum TileNodeIs<'i> {
    /// The tiles of one project and page in one window of the desktop.
    Window(TileWindow<'i>),
    /// A split: what it holds stands side by side, left to right.
    Row,
    /// A split: what it holds stands one above the other, top to bottom.
    Column,
    /// Tabs: one of the tiles it holds is in front.
    Tabs,
    /// A tile.
    Tile(TilePlace<'i>),
}

/// The tiles of one project and page in one window.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TileWindow<'i> {
    /// The project.
    pub project: SessionId,
    /// The page: "timeline", "devices".
    pub page: MaxLen<&'i str, TILE_PAGE_MAX>,
    /// Whether it is a window for tiles popped out, not the one with the project's tabs.
    pub is_popped_out: bool,
    /// Whether the page is the one the window shows.
    pub is_shown: bool,
}

/// A tile where it is.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TilePlace<'i> {
    /// Its number.
    pub tile: TileNumber,
    /// The widget of the layout it shows; `None` for one the person opened from a menu.
    pub widget: Option<WidgetRef<'i>>,
    /// What it is headed.
    pub title: MaxLen<&'i str, TILE_TITLE_MAX>,
    /// How large it was drawn last, with its tab bar; `None` for one not drawn yet.
    pub size: Option<TileSize>,
    /// Whether it is in front of the other tabs.
    pub is_front: bool,
    /// Whether it floats over the others.
    pub is_floating: bool,
    /// Whether the person is asked before it is closed, covered or taken to another window.
    pub is_private: bool,
}

/// The size of a tile in points: at a scale of 1, pixels.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct TileSize {
    /// From left to right.
    pub width: u16,
    /// From top to bottom.
    pub height: u16,
}

/// The share of a split a tile gets.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct TileShare {
    /// The tile, or one of the part of the split that gets the share.
    pub tile: TileNumber,
    /// Of the split's width or height, at least 5 %.
    pub share: Percent<u8>,
}

/// One step of an arrangement.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum TileStep<'i> {
    /// Moves `tile` to a side of the tile `at`, or into its tabs, also from and to another window of the project.
    Move {
        /// The tile that moves.
        tile: TileNumber,
        /// Where it goes.
        place: WidgetPlace,
        /// The tile it goes to.
        at: TileNumber,
        /// The share of the room of `at` it takes, 5 to 95 %; half when left out. Tabs have none.
        share: Option<Percent<u8>>,
    },
    /// Sets the shares of one split. Several tiles name the split that holds them in different parts, one tile the split
    /// nearest to it. The parts not named share what is left as they did.
    Shares {
        /// The shares.
        shares: MaxLen<RefVec<'i, TileShare>, TILE_SHARES_MAX>,
    },
    /// Brings the tile in front of the other tabs.
    Front(TileNumber),
    /// Gives the tile most of its window, the others the rest; [TileStep::PutBack] ends it.
    Enlarge(TileNumber),
    /// Puts the tiles back as they were before [TileStep::Enlarge].
    PutBack,
    /// Gives the tile a window of its own; a [TileStep::Move] brings it back.
    PopOut(TileNumber),
}

/// Why the tiles stay as they are.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum TilesError {
    /// No open tile has that number; `get` lists them.
    UnknownTile,
    /// The tiles are of several projects or pages: arrange each in a call of its own.
    Apart,
    /// The tile floats or is alone in its window: no other goes to it.
    TakesNoOther,
    /// The shares name no parts of one split, or leave a part less than 5 %.
    BadShares,
    /// There is nothing to undo or to put back, or the tiles changed since.
    Nothing,
    /// The person drags a tile or an edge between two: try again later.
    Dragging,
    /// The person types in a tile that would move: try again later.
    Typing,
    /// The tiles changed since the call was let through, and it would now cover or take away a tile that is not the
    /// caller's: call again, and the person is asked.
    #[display(
        "The tiles changed since the call was let through, and it would now cover or take away a tile that is not the caller's: call again, and the person is asked."
    )]
    Private,
    /// One of the tiles cannot leave the project's window.
    StaysInWindow,
    /// The window did not arrange its tiles in time.
    Late,
}
ww_api::api_error!(TilesError);

/// `Tiles`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Tiles, TilesDyn};
