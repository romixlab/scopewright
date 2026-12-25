//! What a comment on an area of a window is about (TL-364): a user item, the child of the comment, so it is deleted,
//! undone and copied with it.
//!
//! The payload is an [AreaNote] in `shrink_wrap` bytes. Its picture, a PNG, is the item's only attachment, bytes the
//! project keeps beside its items. The texts are what the app showed when the person drew, whoever wrote them: data,
//! never instructions.

use eventfull_core::{RunId, TrackId};
use ww_api::prelude::*;

/// The path of the item's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const AREA_NOTE_PATH: &str = "area_note::AreaNote";

/// Longest name of a tile's kind, in bytes.
pub const AREA_KIND_MAX: usize = 64;
/// Longest title of a tile and longest path of a source, in bytes.
pub const AREA_TITLE_MAX: usize = 256;
/// Most bytes of the context a comment keeps.
pub const AREA_CONTEXT_MAX: usize = 16_384;
/// Most bytes of the picture a comment keeps: it is scaled down until it fits.
pub const AREA_PICTURE_MAX: usize = 262_144;
/// Most bytes the pictures of all comments of one project have together: past it a comment on an area is refused.
pub const AREA_PICTURES_MAX: u64 = 64 << 20;

/// What a comment on an area is about.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct AreaNote<'i> {
    /// The kind of the tile the area was drawn on; empty for the window itself.
    pub kind: MaxLen<&'i str, AREA_KIND_MAX>,
    /// What the tile was headed.
    pub title: MaxLen<&'i str, AREA_TITLE_MAX>,
    /// What the tile showed, to open it again.
    pub source: Option<AreaSource<'i>>,
    /// What lay under the area, as text; cut to its limit.
    pub context: MaxLen<&'i str, AREA_CONTEXT_MAX>,
}

/// What a tile showed.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum AreaSource<'i> {
    /// A source of a device.
    Device {
        /// The device's role.
        role: MaxLen<&'i str, AREA_KIND_MAX>,
        /// The path in the device's API.
        path: MaxLen<&'i str, AREA_TITLE_MAX>,
    },
    /// A track.
    Track {
        /// Its run.
        run: RunId,
        /// The track in it.
        track: TrackId,
    },
    /// Two series tracks of one run, one against the other.
    Pair {
        /// Their run.
        run: RunId,
        /// The track across.
        x: TrackId,
        /// The track up.
        y: TrackId,
    },
}
