//! What a sound file said of itself when it was read onto a run (FILE-6): its rate, channels, sample format and length,
//! its container and codec, and its tags.
//!
//! The item is the application item of the record of the run the file was read onto, a run of
//! [TapeKind::File](crate::tape::TapeKind::File): it travels with the run when the project is saved, and when the run is
//! extracted or compared. The payload is a [SoundSource] in shrink_wrap bytes.

use ww_api::prelude::*;
use ww_si::units::{Bit, Channel, Sample};
use ww_si::{Count, Hz};

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE): `sw_items::SoundSource`.
pub const SOUND_SOURCE_PATH: &str = "SoundSource";

/// Longest name of a container or a codec, in bytes.
pub const FORMAT_NAME_MAX: usize = 32;

/// Most tags kept of a file.
pub const TAGS_MAX: usize = 64;

/// Longest name of a tag, in bytes.
pub const TAG_NAME_MAX: usize = 64;

/// Longest value of a tag, in bytes.
pub const TAG_VALUE_MAX: usize = 1024;

/// What a sound file said of itself.
// spirit-level: allow(dead-pub) the wire type that defines the item; std code takes its generated SoundSourceOwned
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SoundSource<'i> {
    /// Samples a second, each with every channel.
    pub rate: Hz<u32>,
    /// Its channels.
    pub channels: Count<Channel, u16>,
    /// How it stores a sample.
    pub format: SampleFormat,
    /// Bits a sample as the file says, which may be fewer than its format holds (20 in 24); none where it does not
    /// say.
    pub bits: Option<Count<Bit, u8>>,
    /// Its samples, each with every channel, as its header counts them; none where it does not say.
    pub samples: Option<Count<Sample, u64>>,
    /// Its container by symphonia's short name: `wave`, `flac`.
    pub container: MaxLen<&'i str, FORMAT_NAME_MAX>,
    /// Its codec by symphonia's short name: `pcm_s24le`, `flac`.
    pub codec: MaxLen<&'i str, FORMAT_NAME_MAX>,
    /// Its tags, in the file's order.
    pub tags: MaxLen<RefVec<'i, SoundTag<'i>>, TAGS_MAX>,
}

/// How a sound file stores a sample.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum SampleFormat {
    /// A signed integer of 8 bits.
    Int8,
    /// A signed integer of 16 bits.
    Int16,
    /// A signed integer of 24 bits.
    Int24,
    /// A signed integer of 32 bits.
    Int32,
    /// A float of 32 bits.
    Float32,
    /// A float of 64 bits.
    Float64,
}

/// A tag of a sound file: a plain name where one fits (`title`, `date`, `originator`), else the file's own key.
// spirit-level: allow(dead-pub) the wire type that defines the item; std code takes its generated SoundTagOwned
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SoundTag<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, TAG_NAME_MAX>,
    /// Its value.
    pub value: MaxLen<&'i str, TAG_VALUE_MAX>,
}
