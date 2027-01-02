//! The format a file looks like by its first bytes alone.

use crate::format::{Format, MAGIC_LEN, Own, WAVE_LEN, by_magic, plain};
use crate::input::field;
use crate::wave::Wave;
use crate::{id3, mpeg};
use exact_units::Bytes;

/// The format a file looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Told {
    /// The format, as a person knows it: `WAV`, `MP4`.
    pub format: &'static str,
    /// What of the file says so.
    pub sign: Sign,
}

/// What tells the format of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// It begins with the mark of its format.
    Mark,
    /// It begins with two frames of sound that follow each other.
    Frames,
    /// It begins with tags as MP3 files have them, and what follows them is not in the bytes at hand or is no sound.
    Tags,
    /// Something else stands before the sound.
    Behind,
}

/// The format of a file of `size` that begins with `head`; none where nothing in it says that it holds sound.
///
/// Opening is less strict: it also takes a damaged start by the file's extension, and four bytes that may begin a frame of
/// MP3, as some texts do. A told file may still hold a codec that is not read.
pub fn told(head: &[u8], size: Bytes<u64>) -> Option<Told> {
    let is_end = head.len() as u64 >= size.get();
    if let Some(tag) = id3::tag_len(head) {
        return Some(behind_tags(head, tag, is_end));
    }
    let magic = head.get(..head.len().min(MAGIC_LEN.get() as usize))?;
    if let Some(format) = by_magic(magic) {
        let is_so = format != Format::Own(Own::Mp4) || is_box(head, size);
        return is_so.then_some(Told { format: name(format), sign: Sign::Mark });
    }
    if let Some(at) = mpeg::first_frame(head, is_end) {
        // zeros before the first frame are common
        let is_first = head.iter().take(at).all(|byte| *byte == 0);
        let sign = if is_first { Sign::Frames } else { Sign::Behind };
        return Some(Told { format: name(Format::Own(Own::Mp3)), sign });
    }
    let own = (0..head.len()).find_map(|at| plain(head.get(at..)?.get(..WAVE_LEN)?))?;
    Some(Told { format: name(Format::Own(own)), sign: Sign::Behind })
}

/// The format of a file that begins with `tag` bytes of tags.
fn behind_tags(head: &[u8], tag: Bytes<u64>, is_end: bool) -> Told {
    let rest = usize::try_from(tag.get()).ok().and_then(|at| head.get(at..)).unwrap_or_default();
    if let Some(own) = plain(rest) {
        return Told { format: name(Format::Own(own)), sign: Sign::Behind };
    }
    let sign = if mpeg::first_frame(rest, is_end).is_some() {
        Sign::Frames
    } else {
        Sign::Tags
    };
    Told { format: name(Format::Own(Own::Mp3)), sign }
}

/// Whether `head` begins with a box of MP4 that fits in a file of `size`. Its name alone also stands in texts.
fn is_box(head: &[u8], size: Bytes<u64>) -> bool {
    let Some(len) = field::<4>(head, 0).map(u32::from_be_bytes) else {
        return false;
    };
    // 0 is a box to the end of the file, 1 one whose length follows
    len <= 1 || (8..=size.get()).contains(&u64::from(len))
}

/// The name of `format`, as a person knows it.
const fn name(format: Format) -> &'static str {
    match format {
        Format::Ogg => "Ogg",
        Format::Own(Own::Wave(Wave::Riff)) => "WAV",
        Format::Own(Own::Wave(Wave::Rf64)) => "RF64",
        Format::Own(Own::Wave(Wave::W64)) => "Wave64",
        Format::Own(Own::Flac) => "FLAC",
        Format::Own(Own::Aiff) => "AIFF",
        Format::Own(Own::Caf) => "CAF",
        Format::Own(Own::Mp4) => "MP4",
        Format::Own(Own::Mp3) => "MP3",
    }
}

#[cfg(test)]
mod tests {
    use super::{Sign, told};
    use exact_units::Bytes;

    /// The format and the sign of the whole file `bytes`.
    fn of(bytes: &[u8]) -> Option<(&'static str, Sign)> {
        told(bytes, Bytes::new(bytes.len() as u64)).map(|told| (told.format, told.sign))
    }

    /// `count` frames of MP3 of 128 kbit/s at 44.1 kHz.
    fn frames(count: usize) -> Vec<u8> {
        let mut frame = vec![0xff, 0xfb, 0x90, 0x64];
        frame.resize(417, 0);
        frame.repeat(count)
    }

    #[test]
    fn a_format_is_told_by_its_mark() {
        assert_eq!(of(b"RIFF\x04\0\0\0WAVEfmt "), Some(("WAV", Sign::Mark)));
        assert_eq!(of(b"BW64\xff\xff\xff\xffWAVE"), Some(("RF64", Sign::Mark)));
        assert_eq!(of(b"fLaC"), Some(("FLAC", Sign::Mark)));
        assert_eq!(of(b"\0\0\0\x0cftypM4A "), Some(("MP4", Sign::Mark)));
        assert_eq!(of(b"RIFF\x04\0\0\0AVI LIST"), None, "a film");
        assert_eq!(of(b""), None);
    }

    #[test]
    fn mp3_is_told_by_two_frames_or_its_tags() {
        assert_eq!(of(&frames(2)), Some(("MP3", Sign::Frames)));
        assert_eq!(of(&[&[0; 700][..], &frames(2)].concat()), Some(("MP3", Sign::Frames)), "zeros before it");
        assert_eq!(of(&[&b"junk"[..], &frames(2)].concat()), Some(("MP3", Sign::Behind)));
        assert_eq!(told(&frames(1), Bytes::new(5000)), None, "what follows the first is not at hand");
        let tags = b"ID3\x04\0\0\0\0\0\x01x";
        assert_eq!(of(&[&tags[..], &frames(2)].concat()), Some(("MP3", Sign::Frames)));
        assert_eq!(of(tags), Some(("MP3", Sign::Tags)));
        assert_eq!(of(b"ID3\x04\0\0\0\0\0\x01xfLaC"), Some(("FLAC", Sign::Behind)));
    }

    #[test]
    fn a_wav_file_is_told_behind_something_else() {
        assert_eq!(of(b"something RIFF\x04\0\0\0WAVE"), Some(("WAV", Sign::Behind)));
    }

    #[test]
    fn a_text_is_no_sound() {
        let long = "Get free sound files here, or skip them. ".repeat(50);
        assert_eq!(of(long.as_bytes()), None, "`free` stands where MP4 has the name of a box");
        // the mark of the order of bytes and an `a` look like the header of a frame
        let wide: Vec<u8> = "\u{feff}a text of UTF-16".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(of(&wide), None);
        assert_eq!(of(b"RIFF is a format of files"), None);
    }
}
