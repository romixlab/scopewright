//! How a source's recordings are laid out on tracks (TL-296), as `session.sources.lay_out` sets it and
//! `session.sources.list` tells it.

use ww_api::prelude::*;
use ww_si::Count;
use ww_si::exact_units::Index;
use ww_si::units::Channel;

/// Most channels of a source a layout leaves out.
pub const TAKE_CHANNELS_OFF_MAX: usize = 256;

/// How the channels recorded are put on tracks.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum TakeSpread {
    /// One track holds them all.
    Together,
    /// A track each.
    Apart,
}

/// Which tracks a recording of a source goes onto.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum TakeOnto {
    /// The tracks of the source's last recording; the time between the two shows as not recorded.
    Last,
    /// Tracks of its own.
    New,
}

/// How a source's recordings are laid out on tracks. A change counts from the next recording on.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TakeLayout<'i> {
    /// How the channels recorded are put on tracks.
    pub spread: TakeSpread,
    /// Which tracks a recording goes onto.
    pub onto: TakeOnto,
    /// The channels not recorded, counted from 0; the source delivers them all the same.
    pub off: MaxLen<RefVec<'i, Index<Channel, u16>>, TAKE_CHANNELS_OFF_MAX>,
}

/// What a source whose channels can be laid out adds to its row.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SourceTakes<'i> {
    /// Channels of the format set on the source; `None` until one is set.
    pub channels: Option<Count<Channel, u16>>,
    /// How its next recording is laid out.
    pub layout: TakeLayout<'i>,
}

#[cfg(feature = "std")]
impl Default for TakeLayoutOwned {
    /// Every channel on one track, each recording on the tracks of the last.
    fn default() -> Self {
        Self {
            spread: TakeSpread::Together,
            onto: TakeOnto::Last,
            off: MaxLen::new(Vec::new()).expect("nothing is under the limit"),
        }
    }
}
