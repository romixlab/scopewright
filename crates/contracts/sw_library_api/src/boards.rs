//! Pictures of circuit boards: what their parts and pins are called, and what each pin carries (DEV-39).

use crate::{DESCRIPTION_MAX, ID_MAX, NAME_MAX};
use ww_api::prelude::*;

/// Most boards listed.
pub const BOARDS_MAX: usize = 64;
/// Most parts that stand out on a board.
pub const BOARD_PARTS_MAX: usize = 200;
/// Most pins one page holds.
pub const BOARD_PINS_PAGE_MAX: usize = 64;

/// A board as the library lists it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct BoardInfo<'i> {
    /// Its id. The files of a project's board are `files/boards/ID.board.toml`, the snapshot of the KiCad file, and
    /// `files/boards/ID.picture.toml`, which names its parts and pins and may be missing.
    pub id: MaxLen<&'i str, ID_MAX>,
    /// What it is called; its id where it cannot be read.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// What it is; may be empty.
    pub about: MaxLen<&'i str, DESCRIPTION_MAX>,
    /// Where it comes from.
    pub origin: BoardOrigin,
    /// Why it cannot be read, with the file and the line; `None` for a good one.
    pub trouble: Option<MaxLen<&'i str, DESCRIPTION_MAX>>,
}

/// Where a board comes from.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum BoardOrigin {
    /// It is part of the app.
    App,
    /// It lies in the caller's project.
    Project,
}

/// A board and the parts that stand out on it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct BoardDetail<'i> {
    /// What the list shows.
    pub info: BoardInfo<'i>,
    /// Its parts that stand out, at most [BOARD_PARTS_MAX].
    pub parts: MaxLen<RefVec<'i, BoardPartInfo<'i>>, BOARD_PARTS_MAX>,
}

/// A part that stands out on a board.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct BoardPartInfo<'i> {
    /// Its reference on the board: "J501".
    pub reference: MaxLen<&'i str, NAME_MAX>,
    /// What it is called.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// What it is for; may be empty.
    pub about: MaxLen<&'i str, DESCRIPTION_MAX>,
    /// What kind of part it is drawn as.
    pub kind: BoardPartKind,
}

/// What kind of part a part of a board is drawn as.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum BoardPartKind {
    /// A flat body.
    Chip,
    /// A plug or a receptacle in a metal shell.
    Plug,
    /// Pins through the board.
    Header,
}

/// One page of a part's pins.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct BoardPinsPage<'i> {
    /// The pins, at most [BOARD_PINS_PAGE_MAX].
    pub pins: MaxLen<RefVec<'i, BoardPin<'i>>, BOARD_PINS_PAGE_MAX>,
    /// The number of the first pin of the next page; `None` after the last.
    pub next: Option<MaxLen<&'i str, NAME_MAX>>,
}

/// A pin of a part.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct BoardPin<'i> {
    /// Its number on the part: "A5".
    pub number: MaxLen<&'i str, NAME_MAX>,
    /// What it is called.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// What it is for; may be empty.
    pub about: MaxLen<&'i str, DESCRIPTION_MAX>,
    /// Its net on the board; `None` where the snapshot names none.
    pub net: Option<MaxLen<&'i str, DESCRIPTION_MAX>>,
    /// What it carries.
    pub carries: PinCarries,
    /// When it is live.
    pub live: PinLive<'i>,
}

/// What a pin of a board carries.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum PinCarries {
    /// A supply.
    Power,
    /// Ground.
    Ground,
    /// USB data.
    Data,
    /// USB Power Delivery: CC.
    Contract,
    /// The side channel of a USB-C plug (SBU).
    Sideband,
    /// Any other signal.
    Signal,
    /// Nothing: the board does not connect it.
    Nothing,
}

/// When a pin of a board is live.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum PinLive<'i> {
    /// Nothing tells it.
    NotTold,
    /// Whenever the device answers.
    Always,
    /// While a property of the device is on.
    With {
        /// The path of the property in the device's own API: "plug.vbus".
        property: MaxLen<&'i str, DESCRIPTION_MAX>,
    },
}
