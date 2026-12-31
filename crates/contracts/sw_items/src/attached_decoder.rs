//! A decoder attached to sources of a project (DEC-12): a user item of the project per attachment, about the whole project,
//! without anchors. It is put as the decoder is attached and deleted as it is detached, so both undo.
//!
//! It says what decodes and what that reads, nothing else. Whether anybody allowed a decoder script to run is not in it: a
//! project may come from anyone, so the app keeps that on its PC. A file is named by its place in the project, never by one on a
//! disk. The payload is an [AttachedDecoder] in `shrink_wrap` bytes.

#[cfg(feature = "std")]
use crate::item;
use ww_api::prelude::*;
use ww_si::Index;
use ww_si::units::{Channel, Item};

/// The path of the item's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const ATTACHED_DECODER_PATH: &str = "attached_decoder::AttachedDecoder";

/// Longest id of a decoder, in bytes.
pub const KEPT_DECODER_ID_MAX: usize = 64;
/// Longest settings of a decoder, in bytes.
pub const KEPT_PARAMS_MAX: usize = 4096;
/// Bytes of the hash of a settings type.
pub const KEPT_PARAMS_HASH_LEN: usize = 8;
/// Longest place of a file in the project, in bytes.
pub const KEPT_FILE_MAX: usize = 1024;
/// Most signals of a file on tracks of their own.
pub const KEPT_LANES_MAX: usize = 64;
/// Longest name of such a signal, in bytes.
pub const KEPT_LANE_NAME_MAX: usize = 257;
/// Most sources a decoder reads: one for each of its lines.
pub const KEPT_SOURCES_MAX: usize = 64;
/// Most lines of a decoder.
pub const KEPT_LINES_MAX: usize = 64;
/// Longest name of a line, in bytes.
pub const KEPT_LINE_NAME_MAX: usize = 64;
/// Most outputs of a decoder.
pub const KEPT_OUTPUTS_MAX: usize = 128;
/// Longest role of a source, in bytes.
pub const KEPT_ROLE_MAX: usize = 32;
/// Longest path of a source and longest name of an output, in bytes.
pub const KEPT_PATH_MAX: usize = 128;
/// Longest name of a decoder, of a crate and of a type, in bytes.
pub const KEPT_NAME_MAX: usize = 128;

/// A decoder attached to sources, as the project stores it.
// spirit-level: allow(dead-pub) the wire type that defines the item; std code takes its generated AttachedDecoderOwned
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct AttachedDecoder<'i> {
    /// Its number, from 1: `decoder-3` has 3. Its outputs are sources under that name.
    pub number: u32,
    /// Which decoder it is.
    pub decoder: KeptDecoder<'i>,
    /// What it was called, for an app that cannot make it now.
    pub name: MaxLen<&'i str, KEPT_NAME_MAX>,
    /// What it reads, one source for each input; for a decoder of lines each source of [Self::lines] once.
    pub sources: MaxLen<RefVec<'i, KeptSource<'i>>, KEPT_SOURCES_MAX>,
    /// Where each of its lines comes from; empty for a decoder that reads items.
    pub lines: MaxLen<RefVec<'i, KeptLine<'i>>, KEPT_LINES_MAX>,
    /// What it wrote, for an app that cannot make it now.
    pub outputs: MaxLen<RefVec<'i, KeptOutput<'i>>, KEPT_OUTPUTS_MAX>,
}

/// Which decoder is attached.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum KeptDecoder<'i> {
    /// One of the app or a script of the project, by its id.
    Named {
        /// The id: `usb-pd`, `script:3`.
        id: MaxLen<&'i str, KEPT_DECODER_ID_MAX>,
        /// The hash of the type of its settings.
        params_hash: [u8; KEPT_PARAMS_HASH_LEN],
        /// Its settings, bytes of that type.
        params: MaxLen<RefVec<'i, u8>, KEPT_PARAMS_MAX>,
    },
    /// One made from a file of the project.
    File {
        /// The place of the file in the project: `files/can/engine.dbc`.
        file: MaxLen<&'i str, KEPT_FILE_MAX>,
        /// The signals that have a track of their own.
        lanes: MaxLen<RefVec<'i, MaxLen<&'i str, KEPT_LANE_NAME_MAX>>, KEPT_LANES_MAX>,
    },
}

/// The type of the items of a track, by the crate that defines it and its path there.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeptType<'i> {
    /// The crate: `sw_items`.
    pub krate: MaxLen<&'i str, KEPT_NAME_MAX>,
    /// The type's path in the crate.
    pub path: MaxLen<&'i str, KEPT_NAME_MAX>,
}

/// A source an attached decoder reads.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeptSource<'i> {
    /// The role of the device, or `decoder-1` for an output of another decoder.
    pub role: MaxLen<&'i str, KEPT_ROLE_MAX>,
    /// The path in the device's API, or the name of the output.
    pub path: MaxLen<&'i str, KEPT_PATH_MAX>,
    /// The type of the items the decoder takes from it.
    pub item: KeptType<'i>,
}

/// A line of an attached decoder and the channel it comes from.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeptLine<'i> {
    /// The line's name: `sck`.
    pub line: MaxLen<&'i str, KEPT_LINE_NAME_MAX>,
    /// Which of the sources has the lane, from 0.
    pub source: Index<Item, u8>,
    /// The channel of the lane, from 0.
    pub channel: Index<Channel, u16>,
}

/// An output of an attached decoder.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeptOutput<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, KEPT_PATH_MAX>,
    /// The type of its items.
    pub item: KeptType<'i>,
    /// Whether each value holds until the next, as a signal does; else each item is a message.
    pub is_held: bool,
}

/// The attachment that the item `value` of type `path` of `krate` holds; none for an item of another type, one that does not
/// read, one of a kind that a later version added, and one whose lines name a source it lacks.
#[cfg(feature = "std")]
pub fn read(krate: &str, path: &str, value: &[u8]) -> Option<AttachedDecoderOwned> {
    let kept: AttachedDecoderOwned = item::read(ATTACHED_DECODER_PATH, (krate, path), value)?;
    let is_known = !matches!(kept.decoder, KeptDecoderOwned::Unknown(_));
    let has_sources = !kept.sources.is_empty() && kept.lines.iter().all(|line| usize::from(line.source.get()) < kept.sources.len());
    (is_known && has_sources && kept.number > 0).then_some(kept)
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;

    fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
        MaxLen::new(text.to_owned()).expect("short")
    }

    fn kept() -> AttachedDecoderOwned {
        let item = || KeptTypeOwned { krate: text("sw_items"), path: text("Text") };
        let decoder = KeptDecoderOwned::Named {
            id: text("spi-lines"),
            params_hash: [1; 8],
            params: MaxLen::new(vec![1, 2]).expect("short"),
        };
        let source = KeptSourceOwned { role: text("la0"), path: text("logic"), item: item() };
        let line = KeptLineOwned { line: text("sck"), source: Index::new(0), channel: Index::new(3) };
        AttachedDecoderOwned {
            number: 1,
            decoder,
            name: text("SPI"),
            sources: MaxLen::new(vec![source]).expect("one"),
            lines: MaxLen::new(vec![line]).expect("one"),
            outputs: MaxLen::new(vec![KeptOutputOwned { name: text("transfers"), item: item(), is_held: false }]).expect("one"),
        }
    }

    fn read_back(kept: &AttachedDecoderOwned) -> Option<AttachedDecoderOwned> {
        let bytes = kept.to_ww_bytes_owned().expect("encodes");
        read(crate::ITEMS_CRATE, ATTACHED_DECODER_PATH, &bytes)
    }

    #[test]
    fn an_attachment_reads_back() {
        assert_eq!(read_back(&kept()), Some(kept()));
        let bytes = kept().to_ww_bytes_owned().expect("encodes");
        assert_eq!(read(crate::ITEMS_CRATE, "Tape", &bytes), None, "another type");
        assert_eq!(read(crate::ITEMS_CRATE, ATTACHED_DECODER_PATH, &bytes[..bytes.len() / 2]), None, "cut");
    }

    #[test]
    fn one_that_cannot_be_is_none() {
        assert_eq!(read_back(&AttachedDecoderOwned { number: 0, ..kept() }), None, "no number");
        let no_sources = AttachedDecoderOwned { sources: MaxLen::new(Vec::new()).expect("none"), ..kept() };
        assert_eq!(read_back(&no_sources), None, "it reads nothing");
        let line = KeptLineOwned { line: text("sck"), source: Index::new(1), channel: Index::new(0) };
        let astray = AttachedDecoderOwned { lines: MaxLen::new(vec![line]).expect("one"), ..kept() };
        assert_eq!(read_back(&astray), None, "its line is of no source");
    }
}
