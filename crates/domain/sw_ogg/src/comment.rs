//! The tags of a stream: its comment header, which Opus and Vorbis write alike.

/// Most tags kept of a file; the rest are left out.
const TAGS_MAX: usize = 64;
/// Most bytes kept of a tag's name or value; a longer one is cut at a character's boundary.
const TAG_BYTES_MAX: usize = 1024;
/// Most tags looked through.
const LOOKED_MAX: usize = 4096;

/// The names of tags as a person reads them, by their key in the file; any other shows by its key.
const NAMES: [(&str, &str); 14] = [
    ("TITLE", "title"),
    ("ARTIST", "artist"),
    ("ALBUM", "album"),
    ("COMMENT", "comment"),
    ("DESCRIPTION", "description"),
    ("DATE", "date"),
    ("LOCATION", "location"),
    ("ENCODER", "encoder"),
    ("ENCODED-BY", "encoded by"),
    ("ENCODED_BY", "encoded by"),
    ("COPYRIGHT", "copyright"),
    ("GENRE", "genre"),
    ("KEYWORDS", "keywords"),
    ("SUBJECT", "subject"),
];

/// Keys whose values are pictures.
const PICTURES: [&str; 3] = ["METADATA_BLOCK_PICTURE", "COVERART", "COVERARTMIME"];

/// The tags in `comment`, a comment header behind its magic, name and value in the file's order. A header that ends early
/// gives the tags before its end.
pub(crate) fn tags(comment: &[u8]) -> Vec<(String, String)> {
    let mut tags = Vec::new();
    let Some((_vendor, rest)) = text(comment) else {
        return tags;
    };
    let Some((_count, mut rest)) = rest.split_first_chunk::<4>() else {
        return tags;
    };
    for _ in 0..LOOKED_MAX {
        let Some((tag, after)) = text(rest) else { break };
        rest = after;
        tags.extend(named(tag));
        if tags.len() >= TAGS_MAX {
            break;
        }
    }
    tags
}

/// The text `bytes` begin with, its length in front of it, and what follows.
fn text(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (len, rest) = bytes.split_first_chunk::<4>()?;
    rest.split_at_checked(usize::try_from(u32::from_le_bytes(*len)).ok()?)
}

/// A tag `KEY=value` by name and value; none for a picture or without a key.
fn named(tag: &[u8]) -> Option<(String, String)> {
    let at = tag.iter().position(|byte| *byte == b'=')?;
    let (key, value) = tag.split_at_checked(at)?;
    let key = cut(key);
    if key.is_empty() || PICTURES.iter().any(|picture| key.eq_ignore_ascii_case(picture)) {
        return None;
    }
    let plain = NAMES
        .iter()
        .find(|(known, _)| key.eq_ignore_ascii_case(known))
        .map(|(_, plain)| (*plain).to_owned());
    Some((plain.unwrap_or(key), cut(value.get(1..)?)))
}

/// `bytes` as a text of at most [TAG_BYTES_MAX] bytes.
fn cut(bytes: &[u8]) -> String {
    let kept = bytes.get(..TAG_BYTES_MAX).unwrap_or(bytes);
    let mut text = String::from_utf8_lossy(kept).into_owned();
    let end = (0..=TAG_BYTES_MAX.min(text.len())).rev().find(|at| text.is_char_boundary(*at));
    text.truncate(end.unwrap_or(0));
    text
}

#[cfg(test)]
mod tests {
    use super::{TAG_BYTES_MAX, TAGS_MAX, tags};

    /// A comment header of `texts`, the first its vendor, behind its magic.
    fn header(texts: &[&[u8]]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (k, text) in texts.iter().enumerate() {
            bytes.extend_from_slice(&u32::try_from(text.len()).expect("short").to_le_bytes());
            bytes.extend_from_slice(text);
            if k == 0 {
                bytes.extend_from_slice(&u32::try_from(texts.len() - 1).expect("few").to_le_bytes());
            }
        }
        bytes
    }

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_owned(), value.to_owned())
    }

    #[test]
    fn known_tags_get_plain_names_and_pictures_are_left_out() {
        let bytes = header(&[
            b"vendor",
            b"title=A=B",
            b"Encoded-By=me",
            b"COVERART=xx",
            b"ROOM=7",
            b"=no key",
            b"no value",
        ]);
        assert_eq!(tags(&bytes), [pair("title", "A=B"), pair("encoded by", "me"), pair("ROOM", "7")]);
    }

    #[test]
    fn a_header_that_ends_early_gives_the_tags_before_its_end() {
        let bytes = header(&[b"v", b"TITLE=one", b"ARTIST=two"]);
        assert_eq!(tags(bytes.get(..bytes.len() - 1).expect("within")), [pair("title", "one")]);
        assert!(tags(bytes.get(..3).expect("within")).is_empty());
        assert!(tags(&[0xff; 8]).is_empty(), "a length past the end");
    }

    #[test]
    fn tags_are_bounded_in_number_and_length() {
        let long = format!("COMMENT={}é", "x".repeat(TAG_BYTES_MAX - 1));
        let mut texts = vec![b"v".as_slice()];
        texts.resize(TAGS_MAX + 10, long.as_bytes());
        let read = tags(&header(&texts));
        assert_eq!(read.len(), TAGS_MAX);
        assert!(read.iter().all(|(_, value)| value.len() <= TAG_BYTES_MAX));
    }
}
