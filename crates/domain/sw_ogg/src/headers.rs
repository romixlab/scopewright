//! The headers of a file: its first sound stream, its tags and where its sound begins.

use crate::head::{First, other};
use crate::packets::Packets;
use crate::page::Pages;
use crate::{OggError, comment, setup};
use exact_units::units::Item;
use exact_units::{Bytes, Count};
use std::io::{Read, Seek};

/// Most pages looked through for the first sound, and again for the headers behind its first: 256 MiB, room for tags with
/// large pictures.
const PAGES_MAX: Count<Item, u32> = Count::new(4096);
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

/// The first sound stream of a file.
struct Stream {
    serial: u32,
    first: First,
    packets: Packets,
}

/// The headers on their way: what was read of them stays here while bytes are lacking.
#[derive(Default)]
pub(crate) struct Reading {
    /// The first sound stream; none before its first page.
    stream: Option<Stream>,
    /// What the first stream of no sound that is read holds.
    met: Option<&'static str>,
    /// A page was found.
    is_ogg: bool,
    /// The pages looked through: for the first sound, then for the headers behind its first.
    looked: Count<Item, u32>,
    /// Where the page looked for now was looked for first.
    before: Option<Bytes<u64>>,
    tags: Option<Tags>,
}

impl Reading {
    /// Reads the headers from `pages`, which stand at the start or where the last call left them.
    ///
    /// # Errors
    ///
    /// After [OggError::Wanted] the same call goes on where this one stopped.
    pub(crate) fn read<R: Read + Seek>(&mut self, pages: &mut Pages<R>) -> Result<Headers, OggError> {
        let mut stream = match self.stream.take() {
            Some(stream) => stream,
            None => {
                let stream = self.first(pages)?;
                self.looked = Count::new(0);
                stream
            }
        };
        match self.rest(pages, &mut stream) {
            Ok((sound_at, setup)) => {
                let tags = self.tags.take();
                Ok(Headers {
                    serial: stream.serial,
                    first: stream.first,
                    setup,
                    is_damaged: tags.is_none(),
                    tags: tags.unwrap_or_default(),
                    sound_at,
                })
            }
            Err(e) => {
                self.stream = Some(stream);
                Err(e)
            }
        }
    }

    /// The first sound stream among the streams that begin the file.
    fn first<R: Read + Seek>(&mut self, pages: &mut Pages<R>) -> Result<Stream, OggError> {
        while self.looked < PAGES_MAX {
            let Some(page) = pages.page()? else { break };
            self.looked += Count::new(1);
            self.is_ogg = true;
            // every stream has its first page before any stream has its second
            if !page.is_first() {
                break;
            }
            let mut packets = Packets::default();
            let begin = packets.take(&page).packets.into_iter().next().unwrap_or_default();
            if let Some(first) = First::read(&begin) {
                return Ok(Stream { serial: page.serial, first: first?, packets });
            }
            self.met = self.met.or(Some(other(&begin).unwrap_or("a codec that is not known")));
        }
        Err(match self.met {
            Some(name) => OggError::Codec(name),
            None if self.is_ogg => OggError::Header("its first page is missing"),
            None => OggError::NotOgg,
        })
    }

    /// Reads the headers of `stream` behind its first: where its sound begins, and its setup header.
    fn rest<R: Read + Seek>(&mut self, pages: &mut Pages<R>, stream: &mut Stream) -> Result<(Bytes<u64>, Vec<u8>), OggError> {
        while self.looked < PAGES_MAX {
            let before = *self.before.get_or_insert(pages.at());
            let page = pages.page()?.ok_or(OggError::Header("the file ends in it"))?;
            self.before = None;
            self.looked += Count::new(1);
            if page.serial != stream.serial {
                continue;
            }
            for packet in stream.packets.take(&page).packets {
                if let Some(found) = end(&stream.first, packet, (before, pages.at()), &mut self.tags)? {
                    return Ok(found);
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
