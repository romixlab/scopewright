//! ID3v2 tags, which stand before the sound of an MP3 file.

use crate::input::{Input, be16, be32, field, known};
use crate::tags::{Tags, latin};
use exact_units::units::Item;
use exact_units::{Bytes, Count};
use std::io;

/// Most tags before the sound.
const TAGS_BEFORE_MAX: u32 = 8;
/// Most frames of a tag looked at.
const FRAMES_MAX: Count<Item, u32> = Count::new(256);
/// Most bytes read of a frame's text.
const TEXT_MAX: Bytes<u32> = Bytes::new(4 << 10);
/// Bytes of the head of a tag.
const HEAD_LEN: Bytes<u64> = Bytes::new(10);
/// The frames that are kept, by the plain name of what they say: first the id of version 3 and 4, then that of version 2.
const NAMES: [([u8; 4], &str); 25] = [
    (*b"TIT2", "title"),
    (*b"TT2 ", "title"),
    (*b"TPE1", "artist"),
    (*b"TP1 ", "artist"),
    (*b"TPE2", "album artist"),
    (*b"TP2 ", "album artist"),
    (*b"TALB", "album"),
    (*b"TAL ", "album"),
    (*b"TDRC", "date"),
    (*b"TYER", "date"),
    (*b"TYE ", "date"),
    (*b"TCON", "genre"),
    (*b"TCO ", "genre"),
    (*b"TCOM", "composer"),
    (*b"TCM ", "composer"),
    (*b"TRCK", "track"),
    (*b"TRK ", "track"),
    (*b"TCOP", "copyright"),
    (*b"TCR ", "copyright"),
    (*b"TENC", "encoded by"),
    (*b"TEN ", "encoded by"),
    (*b"TSSE", "encoder"),
    (*b"TSS ", "encoder"),
    (*b"COMM", "comment"),
    (*b"COM ", "comment"),
];

/// The whole length of the tag `bytes` begin with; none where they begin none.
pub(crate) fn tag_len(bytes: &[u8]) -> Option<Bytes<u64>> {
    let head = field::<10>(bytes, 0).filter(|head| head.starts_with(b"ID3"))?;
    let len = u64::from(seven_bits(field(&head, 6)?)?);
    // a tag may repeat its head at its end
    let foot = if head[5] & 0x10 != 0 { HEAD_LEN } else { Bytes::new(0) };
    Some(HEAD_LEN + Bytes::new(len) + foot)
}

/// The number whose bytes hold 7 bits each; none where one holds 8.
fn seven_bits(bytes: [u8; 4]) -> Option<u32> {
    bytes
        .iter()
        .all(|byte| *byte < 0x80)
        .then(|| bytes.iter().fold(0, |value, byte| value << 7 | u32::from(*byte)))
}

/// Keeps what the tags at the start of `input` say in `tags`: where the sound begins.
pub(crate) fn read(input: &mut Input, tags: &mut Tags) -> io::Result<Bytes<u64>> {
    let mut at = Bytes::new(0);
    for _ in 0..TAGS_BEFORE_MAX {
        let Some(head) = input.array::<10>(at)? else { break };
        let Some(len) = tag_len(&head) else { break };
        let from = Bytes::new(at.get().saturating_add(HEAD_LEN.get()));
        at = Bytes::new(at.get().saturating_add(len.get()));
        // a tag written so that no frame of sound seems to be in it has other lengths than it says; an extended head is rare
        if head[5] & 0xc0 == 0 {
            read_frames(input, head[3], (from, at), tags)?;
        }
    }
    Ok(at)
}

/// Keeps the text frames between `from` and `to`, of a tag of `version`.
fn read_frames(input: &mut Input, version: u8, (from, to): (Bytes<u64>, Bytes<u64>), tags: &mut Tags) -> io::Result<()> {
    let mut at = from;
    let head_len = Bytes::new(if version == 2 { 6 } else { 10 });
    let mut bytes = Vec::new();
    for _ in 0..FRAMES_MAX.get() {
        let Some(body) = at.checked_add(head_len).filter(|body| *body < to) else {
            break;
        };
        let Some(head) = input.array::<10>(at)? else { break };
        let Some((id, len)) = frame(version, head) else { break };
        let len = Bytes::new(u64::from(len.get()));
        let Some(name) = known(id, &NAMES) else {
            at = body.saturating_add(len);
            continue;
        };
        let there = (to - body).min(len).min(Bytes::new(u64::from(TEXT_MAX.get())));
        input.read(body, Bytes::new(there.get() as u32), &mut bytes)?;
        if let Some(value) = text(id, &bytes) {
            tags.put(name, &value);
        }
        at = body.saturating_add(len);
    }
    Ok(())
}

/// The id and length of a frame of a tag of `version`; none past the last one.
fn frame(version: u8, head: [u8; 10]) -> Option<([u8; 4], Bytes<u32>)> {
    let (id, len) = match version {
        2 => ([head[0], head[1], head[2], b' '], u32::from_be_bytes([0, head[3], head[4], head[5]])),
        4 => (field(&head, 0)?, seven_bits(field(&head, 4)?)?),
        _ => (field(&head, 0)?, be32(&head, 4)?),
    };
    (id[0] != 0).then_some((id, Bytes::new(len)))
}

/// The text of the frame `id` in `bytes`; none where its character set is unknown.
fn text(id: [u8; 4], bytes: &[u8]) -> Option<String> {
    let (set, body) = bytes.split_first()?;
    let whole = match set {
        0 => latin(body),
        1 | 2 => utf16(body),
        3 => String::from_utf8_lossy(body).into_owned(),
        _ => return None,
    };
    if !id.starts_with(b"COM") {
        return Some(whole.split('\0').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("; "));
    }
    // a comment begins with a language of 3 bytes and a title that ends with a zero
    let body = body.get(3..)?;
    let whole = match set {
        0 => latin(body),
        1 | 2 => utf16(body),
        _ => String::from_utf8_lossy(body).into_owned(),
    };
    whole.split_once('\0').map(|(_, comment)| comment.trim_start_matches('\u{feff}').to_owned())
}

/// The text of UTF-16 in `bytes`, big-endian unless a mark at the start says otherwise.
fn utf16(bytes: &[u8]) -> String {
    let is_little = bytes.starts_with(&[0xff, 0xfe]);
    let units = (0..bytes.len() / 2).filter_map(|n| be16(bytes, n * 2));
    let units = units.map(|unit| if is_little { unit.swap_bytes() } else { unit });
    let text: String = char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
    text.trim_start_matches('\u{feff}').to_owned()
}

#[cfg(test)]
mod tests {
    use super::{read, tag_len, text};
    use crate::input::Input;
    use crate::tags::Tags;
    use exact_units::Bytes;
    use std::io::Cursor;

    #[test]
    fn the_text_of_every_character_set_is_read() {
        assert_eq!(text(*b"TIT2", b"\0t\xf6ne").as_deref(), Some("t\u{f6}ne"));
        assert_eq!(text(*b"TIT2", b"\x01\xff\xfet\0\xf6\0").as_deref(), Some("t\u{f6}"));
        assert_eq!(text(*b"TIT2", b"\x02\0t\0\xf6").as_deref(), Some("t\u{f6}"));
        assert_eq!(text(*b"TPE1", b"\x03one\0two\0").as_deref(), Some("one; two"));
        assert_eq!(text(*b"COMM", b"\0eng\0said").as_deref(), Some("said"));
        assert_eq!(text(*b"COMM", b"\x01eng\xff\xfe\0\0\xff\xfes\0").as_deref(), Some("s"));
        assert_eq!(text(*b"COMM", b"\0e"), None);
    }

    #[test]
    fn a_tag_is_passed_and_its_text_kept() {
        let tag = *b"ID3\x03\0\0\0\0\0\x1bPRIV\0\0\0\x02\0\0xxTIT2\0\0\0\x05\0\0\0toneEND";
        assert_eq!(tag_len(&tag), Some(Bytes::new(37)));
        assert_eq!(tag_len(b"ID3\x03\0\0\0\0\0\x80"), None);
        let mut input = Input::new(Box::new(Cursor::new(tag))).expect("opens");
        let mut tags = Tags::default();
        assert_eq!(read(&mut input, &mut tags).expect("reads"), Bytes::new(37));
        assert_eq!(tags.into_list(), [("title".to_owned(), "tone".to_owned())]);
    }
}
