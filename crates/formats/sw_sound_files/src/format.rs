//! Which format a file is of, told from its bytes.

use crate::input::{Input, field, known};
use crate::opened::Opened;
use crate::wave::{W64_ID, Wave};
use crate::{SoundFileError, aiff, caf, flac, id3, mp4, mpeg, wave};
use exact_units::Bytes;
use std::io;

/// Most bytes that tell a format.
pub(crate) const MAGIC_LEN: Bytes<u32> = Bytes::new(16);
/// Most bytes at the start of a file searched for a WAV or FLAC file with something else before it.
const SEARCH_MAX: Bytes<u64> = Bytes::new(1 << 20);
/// Bytes searched at once.
const SEARCH_LEN: Bytes<u32> = Bytes::new(64 << 10);
/// Bytes that tell a WAV file: its mark, its length and its kind.
pub(crate) const WAVE_LEN: usize = 12;
/// What the files of one format begin with.
const MAGICS: [([u8; 4], Format); 5] = [
    (*b"OggS", Format::Ogg),
    (*b"fLaC", Format::Own(Own::Flac)),
    (*b"RF64", Format::Own(Own::Wave(Wave::Rf64))),
    (*b"BW64", Format::Own(Own::Wave(Wave::Rf64))),
    (*b"caff", Format::Own(Own::Caf)),
];
/// The kinds of `FORM` that are AIFF.
const AIFF_KINDS: [[u8; 4]; 2] = [*b"AIFF", *b"AIFC"];
/// The boxes an MP4 file may begin with.
const MP4_NAMES: [[u8; 4]; 6] = [*b"ftyp", *b"moov", *b"mdat", *b"free", *b"skip", *b"wide"];

/// The formats, by the reader each has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Ogg,
    Own(Own),
}

/// The formats this crate itself reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Own {
    Wave(Wave),
    Flac,
    Aiff,
    Caf,
    Mp4,
    Mp3,
}

impl Own {
    /// Opens the sound in `input`, a file of this format that begins at `at`.
    pub(crate) fn open(self, input: &mut Input, at: Bytes<u64>) -> Result<Opened, SoundFileError> {
        match self {
            Self::Wave(wave) => wave::open(input, wave, at),
            Self::Flac => flac::open(input, at),
            Self::Aiff => aiff::open(input),
            Self::Caf => caf::open(input),
            Self::Mp4 => mp4::open(input),
            Self::Mp3 => mpeg::open(input),
        }
    }
}

/// The format of `input`, and where its file begins: by its first bytes, or by its `extension` where they are of none, so a
/// damaged start still goes to a reader that passes it. None for one of no format.
pub(crate) fn format_of(input: &mut Input, extension: Option<&str>) -> io::Result<Option<(Format, Bytes<u64>)>> {
    let start = Bytes::new(0);
    let mut magic = Vec::new();
    input.read(start, MAGIC_LEN, &mut magic)?;
    if let Some(tag) = id3::tag_len(&magic) {
        // some programs put the tags of MP3 before other sound
        input.read(tag, Bytes::new(WAVE_LEN as u32), &mut magic)?;
        return Ok(Some(plain(&magic).map_or((Format::Own(Own::Mp3), start), |own| (Format::Own(own), tag))));
    }
    if let Some(format) = by_magic(&magic) {
        return Ok(Some((format, start)));
    }
    // a RIFF file of another kind is no damaged one
    let is_damaged = !magic.starts_with(b"RIFF");
    if let Some(format) = by_name(&magic, extension).filter(|_| is_damaged) {
        return Ok(Some((format, start)));
    }
    search(input)
}

/// WAV or FLAC, where `bytes` begin such a file.
pub(crate) fn plain(bytes: &[u8]) -> Option<Own> {
    if bytes.starts_with(b"fLaC") {
        return Some(Own::Flac);
    }
    let is_wave = bytes.starts_with(b"RIFF") && bytes.get(8..WAVE_LEN) == Some(b"WAVE".as_slice());
    is_wave.then_some(Own::Wave(Wave::Riff))
}

/// The format of a file that begins with `magic`; none for bytes of none.
pub(crate) fn by_magic(magic: &[u8]) -> Option<Format> {
    if let Some(own) = plain(magic) {
        return Some(Format::Own(own));
    }
    let id = field::<4>(magic, 0)?;
    if let Some(format) = known(id, &MAGICS) {
        return Some(format);
    }
    if id == *b"FORM" {
        let is_read = field(magic, 8).is_some_and(|kind| AIFF_KINDS.contains(&kind));
        return is_read.then_some(Format::Own(Own::Aiff));
    }
    if magic == W64_ID {
        return Some(Format::Own(Own::Wave(Wave::W64)));
    }
    let is_mp4 = field(magic, 4).is_some_and(|name| MP4_NAMES.contains(&name));
    is_mp4.then_some(Format::Own(Own::Mp4))
}

/// The format of a file by its `extension`, where its first bytes, `magic`, are of none.
fn by_name(magic: &[u8], extension: Option<&str>) -> Option<Format> {
    let is_named = |names: &[&str]| extension.is_some_and(|own| names.iter().any(|name| own.eq_ignore_ascii_case(name)));
    if is_named(&["ogg", "oga", "opus"]) {
        return Some(Format::Ogg);
    }
    (is_named(&["mp3"]) || mpeg::is_frame(magic)).then_some(Format::Own(Own::Mp3))
}

/// The first WAV or FLAC file in the first [SEARCH_MAX] of `input`, and where it begins.
fn search(input: &mut Input) -> io::Result<Option<(Format, Bytes<u64>)>> {
    let mut bytes = Vec::new();
    let mut from = 0;
    while from < SEARCH_MAX.get() {
        // a mark that begins in this stretch is whole
        input.read(Bytes::new(from), SEARCH_LEN + Bytes::new(WAVE_LEN as u32), &mut bytes)?;
        let marks = bytes.iter().enumerate().filter(|(_, byte)| matches!(byte, b'R' | b'f'));
        let found = marks.map(|(at, _)| at).find_map(|at| Some((at, plain(bytes.get(at..)?)?)));
        if let Some((at, own)) = found {
            return Ok(Some((Format::Own(own), Bytes::new(from + at as u64))));
        }
        from += u64::from(SEARCH_LEN.get());
        if from >= input.len().get() {
            break;
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::{Format, Own, SEARCH_LEN, format_of};
    use crate::input::Input;
    use crate::wave::Wave;
    use std::io::Cursor;

    /// The format of the file `bytes` with `extension`, and where it begins.
    fn found(bytes: &[u8], extension: Option<&str>) -> Option<(Format, u64)> {
        let mut input = Input::new(Box::new(Cursor::new(bytes.to_vec()))).expect("opens");
        format_of(&mut input, extension).expect("bytes read").map(|(format, at)| (format, at.get()))
    }

    #[test]
    fn a_file_is_known_by_its_first_bytes_then_by_its_name() {
        let is = |bytes, extension| found(bytes, extension).map(|(format, _)| format);
        let own = |own| Some(Format::Own(own));
        assert_eq!(is(b"OggS and more", None), Some(Format::Ogg));
        assert_eq!(is(b"OggS and more", Some("wav")), Some(Format::Ogg), "the bytes win");
        assert_eq!(is(b"RIFF\x04\0\0\0WAVE", Some("ogg")), own(Own::Wave(Wave::Riff)), "the bytes win");
        assert_eq!(is(b"RIFF and more", Some("ogg")), None, "the bytes win");
        assert_eq!(is(b"damaged", Some("OPUS")), Some(Format::Ogg));
        assert_eq!(is(b"damaged", Some("MP3")), own(Own::Mp3));
        assert_eq!(is(b"", Some("wav")), None);
        assert_eq!(is(b"fLaC", None), own(Own::Flac));
        assert_eq!(is(b"BW64\xff\xff\xff\xffWAVE", None), own(Own::Wave(Wave::Rf64)));
        assert_eq!(is(b"FORM\0\0\0\x04AIFC", None), own(Own::Aiff));
        assert_eq!(is(b"FORM\0\0\0\x048SVX", None), None, "no sound that is read");
        assert_eq!(is(b"\0\0\0\x18ftypM4A ", None), own(Own::Mp4));
        assert_eq!(is(b"\xff\xfb\x90\x64", None), own(Own::Mp3));
        assert_eq!(is(b"ID3\x04\0\0\0\0\0\x01x\xff\xfb\x90\x64", None), own(Own::Mp3));
        assert_eq!(is(b"ID3\x04\0\0\0\0\0\x01x", None), own(Own::Mp3), "it ends behind the tag");
    }

    #[test]
    fn a_wav_or_flac_file_is_found_behind_something_else() {
        let tagged = b"ID3\x04\0\0\0\0\0\x01xfLaC";
        assert_eq!(found(tagged, None), Some((Format::Own(Own::Flac), 11)));
        // over the border of two stretches, behind a RIFF file of another kind
        let mut bytes = b"RIFF\x04\0\0\0AVI ".to_vec();
        bytes.resize(SEARCH_LEN.get() as usize - 2, b'R');
        bytes.extend_from_slice(b"RIFF\x04\0\0\0WAVE");
        assert_eq!(found(&bytes, None), Some((Format::Own(Own::Wave(Wave::Riff)), u64::from(SEARCH_LEN.get()) - 2)));
        bytes.pop();
        assert_eq!(found(&bytes, Some("wav")), None);
    }
}
