//! The headers of a file: its first sound stream, its tags and where its sound begins.

use crate::head::{First, other};
use crate::packets::Packets;
use crate::page::Pages;
use crate::{OggError, comment, setup};
use exact_units::Bytes;
use std::io::{Read, Seek};

/// Most pages looked through for the headers: 256 MiB, room for tags with large pictures.
const PAGES_MAX: usize = 4096;
/// The magic of an Opus stream's tags.
const OPUS_TAGS: &[u8] = b"OpusTags";
/// The magic of a Vorbis stream's tags.
const VORBIS_TAGS: &[u8] = b"\x03vorbis";

/// The headers of a file's first sound stream.
pub(crate) struct Headers {
    /// Which stream of the file it is.
    pub(crate) serial: u32,
    pub(crate) first: First,
    /// The setup header; empty for Opus, which has none.
    pub(crate) setup: Vec<u8>,
    pub(crate) tags: Vec<(String, String)>,
    /// Where the pages of sound begin.
    pub(crate) sound_at: Bytes<u64>,
    /// The tags are missing.
    pub(crate) is_damaged: bool,
}

impl Headers {
    /// Reads the headers from `pages`, which stand at the start.
    pub(crate) fn read<R: Read + Seek>(pages: &mut Pages<R>) -> Result<Self, OggError> {
        let (serial, first, mut packets) = first(pages)?;
        let mut tags = None;
        for _ in 0..PAGES_MAX {
            let before = pages.at();
            let page = pages.page()?.ok_or(OggError::Header("the file ends in it"))?;
            if page.serial != serial {
                continue;
            }
            for packet in packets.take(&page).packets {
                if let Some((sound_at, setup)) = end(&first, packet, (before, pages.at()), &mut tags)? {
                    return Ok(Self {
                        serial,
                        first,
                        setup,
                        is_damaged: tags.is_none(),
                        tags: tags.unwrap_or_default(),
                        sound_at,
                    });
                }
            }
        }
        Err(OggError::Header("it does not end"))
    }
}

/// The tags of a stream: names and values.
type Tags = Vec<(String, String)>;

/// Where the sound begins, and the setup header, when `packet`, one behind `first`, ends the headers; none while more of
/// them follow. Its page stands between `before` and `after`. The tags it holds go to `tags`.
fn end(
    first: &First,
    packet: Vec<u8>,
    (before, after): (Bytes<u64>, Bytes<u64>),
    tags: &mut Option<Tags>,
) -> Result<Option<(Bytes<u64>, Vec<u8>)>, OggError> {
    match next(first, &packet) {
        Next::Tags(read) => {
            *tags = Some(read);
            // a Vorbis stream has its setup behind them
            Ok(matches!(first, First::Opus(_)).then(|| (after, Vec::new())))
        }
        Next::Setup => Ok(Some((after, packet))),
        // the page of the tags is lost, and this is one of sound
        Next::Sound if matches!(first, First::Opus(_)) => Ok(Some((before, Vec::new()))),
        Next::Sound => Err(OggError::Header("its setup is missing")),
    }
}

/// What a packet behind the first is.
enum Next {
    Tags(Tags),
    Setup,
    Sound,
}

/// What `packet`, one behind `first`, is.
fn next(first: &First, packet: &[u8]) -> Next {
    let magic = match first {
        First::Opus(_) => OPUS_TAGS,
        First::Vorbis(_) => VORBIS_TAGS,
    };
    if let Some(tags) = packet.strip_prefix(magic) {
        return Next::Tags(comment::tags(tags));
    }
    if matches!(first, First::Vorbis(_)) && packet.starts_with(setup::MAGIC) {
        return Next::Setup;
    }
    Next::Sound
}

/// The first sound stream among the streams that begin the file: its number, its first header and what puts its packets
/// together.
fn first<R: Read + Seek>(pages: &mut Pages<R>) -> Result<(u32, First, Packets), OggError> {
    let mut met = None;
    let mut is_ogg = false;
    for _ in 0..PAGES_MAX {
        let Some(page) = pages.page()? else { break };
        is_ogg = true;
        // every stream has its first page before any stream has its second
        if !page.is_first() {
            break;
        }
        let mut packets = Packets::default();
        let begin = packets.take(&page).packets.into_iter().next().unwrap_or_default();
        if let Some(first) = First::read(&begin) {
            return Ok((page.serial, first?, packets));
        }
        met = met.or(Some(other(&begin).unwrap_or("a codec that is not known")));
    }
    Err(match met {
        Some(name) => OggError::Codec(name),
        None if is_ogg => OggError::Header("its first page is missing"),
        None => OggError::NotOgg,
    })
}
