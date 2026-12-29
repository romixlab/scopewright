//! FLAC files: blocks that say what the sound is, then its frames. `symphonia-bundle-flac` decodes the frames.

mod frames;
mod head;

pub(crate) use frames::Frames;

use crate::coded::{Codec, Coded, Kept, decoder};
use crate::error::SoundFileError;
use crate::head::{Damage, Encoding, Ends, Head};
use crate::input::{Input, le32};
use crate::meter::STEP_MAX;
use crate::opened::Opened;
use crate::tags::Tags;
use exact_units::units::Item;
use exact_units::{Bytes, Count};
use head::{HEAD_MAX, INFO_LEN, Info};
use std::io;

const CONTAINER: &str = "FLAC";
/// Bytes a file begins with.
const MARK_LEN: u64 = 4;
/// Most blocks before the sound.
const BLOCKS_MAX: Count<Item, u32> = Count::new(1 << 16);
/// Most bytes of tags read: two of the longest blocks.
const TAGS_LEN_MAX: Bytes<u32> = Bytes::new(32 << 20);
/// Bytes searched at once for the first frame.
const SEARCH_LEN: Bytes<u32> = Bytes::new(64 << 10);
/// The names of tags as a person reads them, by their key in the file in lower case; any other shows by its key.
const NAMES: [(&str, &str); 12] = [
    ("title", "title"),
    ("artist", "artist"),
    ("album", "album"),
    ("comment", "comment"),
    ("description", "description"),
    ("date", "date"),
    ("encoder", "encoder"),
    ("encoded-by", "encoded by"),
    ("encodedby", "encoded by"),
    ("engineer", "engineer"),
    ("copyright", "copyright"),
    ("genre", "genre"),
];
/// Keys whose values are pictures.
const PICTURES: [&str; 2] = ["metadata_block_picture", "coverart"];

/// What the blocks before the sound say.
struct Blocks {
    info: [u8; INFO_LEN],
    tags: Tags,
    /// Where they end.
    end: u64,
}

/// Opens the sound in `input`, a FLAC file that begins at `start`.
pub(crate) fn open(input: &mut Input, start: Bytes<u64>) -> Result<Opened, SoundFileError> {
    let blocks = read_blocks(input, start.get().saturating_add(MARK_LEN))?;
    let info = Info::of(&blocks.info).ok_or(SoundFileError::header(CONTAINER, "what it says of its sound makes no sense"))?;
    let from = first_frame(input, blocks.end, &info)?;
    let from = from.ok_or(SoundFileError::header(CONTAINER, "it has no frame of sound"))?;
    let packets = Box::new(Frames::new(info, from));
    let coded = Coded::new(packets, decoder(Codec::Flac, &blocks.info)?, info.shape, Kept::default());
    let head = Head {
        container: "flac",
        codec: "flac",
        bits: Some(info.bits),
        encoding: Encoding::of_bits(info.bits),
        shape: info.shape,
        samples: info.samples,
        ends: Ends::Whole,
        tags: blocks.tags.into_list(),
    };
    Ok(Opened { head, body: coded.into(), damage: Damage::default() })
}

/// Reads the blocks of `input` from `at` on. Pictures and the table to seek by are passed.
fn read_blocks(input: &mut Input, mut at: u64) -> Result<Blocks, SoundFileError> {
    let (mut info, mut tags, mut bytes) = (None, Tags::default(), Vec::new());
    let mut left = TAGS_LEN_MAX.get();
    for _ in 0..BLOCKS_MAX.get() {
        let Some([kind, a, b, c]) = input.array::<4>(Bytes::new(at))? else {
            break;
        };
        let len = u32::from_be_bytes([0, a, b, c]);
        let body = Bytes::new(at.saturating_add(4));
        match kind & 0x7f {
            0 if info.is_none() && len as usize == INFO_LEN => info = input.array(body)?,
            4 => {
                let read = len.min(left);
                left -= read;
                input.read(body, Bytes::new(read), &mut bytes)?;
                read_tags(&bytes, &mut tags);
            }
            _ => {}
        }
        at = body.get().saturating_add(u64::from(len));
        // the first bit says that it is the last one
        if kind & 0x80 != 0 {
            break;
        }
    }
    let info = info.ok_or(SoundFileError::header(CONTAINER, "it does not say what its sound is"))?;
    Ok(Blocks { info, tags, end: at })
}

/// Where the first frame of `input` stands, a file that says `info`: at `from`, or after what stands there instead.
fn first_frame(input: &mut Input, from: u64, info: &Info) -> io::Result<Option<Bytes<u64>>> {
    let mut bytes = Vec::new();
    let (mut at, stop) = (from, from.saturating_add(STEP_MAX.get()));
    while at < stop {
        input.read(Bytes::new(at), SEARCH_LEN, &mut bytes)?;
        let is_end = bytes.len() < SEARCH_LEN.get() as usize;
        if let Some((found, _)) = info.find(&bytes, 0, None, is_end) {
            return Ok(Some(Bytes::new(at.saturating_add(found as u64))));
        }
        if is_end {
            break;
        }
        // a header may begin in the last bytes
        at = at.saturating_add(u64::from(SEARCH_LEN.get()) - (HEAD_MAX as u64 - 1));
    }
    Ok(None)
}

/// Keeps the tags in `block`, a comment as Vorbis writes it: those before its end where it is cut.
fn read_tags(block: &[u8], tags: &mut Tags) {
    // the first text names the writer, and the count of tags follows it
    let Some((_, rest)) = text(block) else { return };
    let mut rest = rest.get(4..).unwrap_or_default();
    while let Some((tag, after)) = text(rest) {
        rest = after;
        let tag = String::from_utf8_lossy(tag);
        let Some((key, value)) = tag.split_once('=') else { continue };
        let key: String = key.chars().filter(|c| matches!(c, ' '..='~')).collect();
        let lower = key.to_ascii_lowercase();
        if PICTURES.contains(&lower.as_str()) || is_chapter(&lower) {
            continue;
        }
        let plain = NAMES.iter().find(|(own, _)| *own == lower).map(|(_, plain)| *plain);
        tags.keep(plain.unwrap_or(&key), value);
    }
}

/// The text `bytes` begin with, its length in front of it, and what follows.
fn text(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let len = le32(bytes, 0)?;
    bytes.get(4..)?.split_at_checked(len as usize)
}

/// Whether `key`, in lower case, is of a chapter: `chapter`, its number in three digits, and maybe what of it.
fn is_chapter(key: &str) -> bool {
    let number = key.strip_prefix("chapter").and_then(|rest| rest.as_bytes().get(..3));
    number.is_some_and(|number| number.iter().all(u8::is_ascii_digit))
}

#[cfg(test)]
mod tests {
    use super::read_tags;
    use crate::tags::Tags;

    #[test]
    fn tags_get_plain_names_and_pictures_and_chapters_are_left_out() {
        let texts = [
            "TITLE=A=B",
            "Encoded-By=me",
            "ROOM=7",
            "ROOM=7",
            "COVERART=xx",
            "CHAPTER001=00:00:01.000",
            "CHAPTER001NAME=one",
            "chapters=2",
            "no value",
            "YEAR=2026",
        ];
        let mut block = b"\x02\0\0\0me\x0a\0\0\0".to_vec();
        for text in texts {
            block.extend_from_slice(&(text.len() as u32).to_le_bytes());
            block.extend_from_slice(text.as_bytes());
        }
        let read = |block: &[u8]| {
            let mut tags = Tags::default();
            read_tags(block, &mut tags);
            tags.into_list()
        };
        let pairs = [
            ("title", "A=B"),
            ("encoded by", "me"),
            ("ROOM", "7"),
            ("chapters", "2"),
            ("YEAR", "2026"),
        ];
        let pairs = pairs.map(|(name, value)| (name.to_owned(), value.to_owned()));
        assert_eq!(read(&block), pairs);
        block.pop();
        assert_eq!(read(&block), pairs[..4], "the last one is cut");
        assert!(read(&[0xff; 8]).is_empty(), "a length past the end");
    }

    /// A tag as a comment block holds it.
    fn counted(text: &str) -> Vec<u8> {
        let len = u32::try_from(text.len()).expect("short");
        [&len.to_le_bytes(), text.as_bytes()].concat()
    }

    #[test]
    fn the_date_is_found_in_any_case_and_not_in_a_tag_cut_short() {
        let date = |tag: &str, cut: usize| {
            let mut block = [counted("sw"), 1_u32.to_le_bytes().to_vec(), counted("TITLE=take"), counted(tag)].concat();
            block.truncate(block.len() - cut);
            let mut tags = Tags::default();
            read_tags(&block, &mut tags);
            tags.into_list().into_iter().find(|(name, _)| name == "date").map(|(_, value)| value)
        };
        for tag in ["DATE=2026-12-17", "date=2026-12-17", "Date=2026-12-17"] {
            assert_eq!(date(tag, 0).as_deref(), Some("2026-12-17"), "{tag}");
        }
        assert_eq!(date("DATE=2026-12-17", 3), None, "cut short");
    }
}
