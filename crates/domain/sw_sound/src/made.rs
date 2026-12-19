//! When a sound file says it was made, and what says so (FILE-4): a Broadcast WAV's `bext` origination, a WAV's
//! `LIST` `INFO` creation date, a FLAC file's `DATE` tag, else the time the file was last modified.
//!
//! Each may be wrong: a tag is written by hand or by a tool without a zone, and a copy changes a file's modification
//! time. A caller shows where the time came from.
//!
//! Zero is not a time: a time before [DATED_FROM] is the zero of a clock nobody set, and says nothing of when the file
//! was made, so it counts as no date.

use crate::bext::{riff_times, written_time};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;
use ww_si::Nanos;

/// Most metadata blocks of a FLAC file looked through for its tags.
const BLOCKS_MAX: u32 = 64;
/// Most bytes of a FLAC file's tags read: past it, the tags are taken to hold no date.
const TAGS_MAX: u32 = 64 * 1024;
/// Most tags of a FLAC file looked through.
const COMMENTS_MAX: u32 = 256;
/// The FLAC metadata block of tags, a Vorbis comment.
const VORBIS_COMMENT: u8 = 4;

/// The first time taken as a date, 1981-01-01 00:00 UTC, in nanoseconds since the Unix epoch. A device without a set
/// clock counts from its zero: the Unix epoch, the FAT file system's 1980-01-01, GPS's 1980-01-06. Its files carry
/// such a time, a few days past that zero at most.
pub const DATED_FROM: Nanos<i64> = Nanos::new(347_155_200_000_000_000);

/// Whether `at`, UTC since the Unix epoch, is a date: not before [DATED_FROM].
pub(crate) fn is_date(at: &Nanos<i64>) -> bool {
    at.get() >= DATED_FROM.get()
}

/// What says when a sound file was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MadeSource {
    /// A Broadcast WAV's `bext` origination date and time.
    Bext,
    /// A WAV's `LIST` `INFO` creation date (`ICRD`), at midnight where it holds no time.
    ListInfo,
    /// A FLAC file's `DATE` tag, at midnight where it holds no time.
    FlacTag,
    /// The time the file was last modified: a copy sets it anew.
    Modified,
}

/// When the sound file at `path` says it was made, UTC since the Unix epoch, and what says so: its own header first,
/// then its modification time. A time before [DATED_FROM] counts as none. `None` for a file that cannot be read or
/// holds no date.
pub fn made(path: &Path) -> Option<(Nanos<i64>, MadeSource)> {
    header_made(path).or_else(|| modified(path).map(|at| (at, MadeSource::Modified)))
}

/// When the sound file at `path` says it was made by its own header: `bext`, else `ICRD`, else a FLAC `DATE`; each
/// before [DATED_FROM] counts as none.
pub fn header_made(path: &Path) -> Option<(Nanos<i64>, MadeSource)> {
    let riff = riff_times(path);
    riff.bext
        .map(|at| (at, MadeSource::Bext))
        .or_else(|| riff.created.map(|at| (at, MadeSource::ListInfo)))
        .or_else(|| flac_date(path).filter(is_date).map(|at| (at, MadeSource::FlacTag)))
}

/// The time the file at `path` was last modified.
fn modified(path: &Path) -> Option<Nanos<i64>> {
    let since = std::fs::metadata(path).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(Nanos::new(i64::try_from(since.as_nanos()).ok()?)).filter(is_date)
}

/// The `DATE` tag of the FLAC file at `path`.
fn flac_date(path: &Path) -> Option<Nanos<i64>> {
    let mut file = File::open(path).ok()?;
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).ok()?;
    if &magic != b"fLaC" {
        return None;
    }
    let len = find_block(&mut file, VORBIS_COMMENT)?;
    if len > TAGS_MAX {
        return None;
    }
    let mut tags = vec![0u8; usize::try_from(len).ok()?];
    file.read_exact(&mut tags).ok()?;
    date_tag(&tags)
}

/// The length of the first FLAC metadata block of type `kind`, `file` read to its start; `None` past the last block
/// or [BLOCKS_MAX] blocks.
fn find_block(file: &mut File, kind: u8) -> Option<u32> {
    for _ in 0..BLOCKS_MAX {
        let mut head = [0u8; 4];
        file.read_exact(&mut head).ok()?;
        let len = u32::from_be_bytes([0, head[1], head[2], head[3]]);
        if head[0] & 0x7f == kind {
            return Some(len);
        }
        if head[0] & 0x80 != 0 {
            return None;
        }
        file.seek(SeekFrom::Current(i64::from(len))).ok()?;
    }
    None
}

/// The time the `DATE` tag of a Vorbis comment `block` says.
fn date_tag(block: &[u8]) -> Option<Nanos<i64>> {
    let mut read = Cursor { block, at: 0 };
    read.counted()?;
    let comments = read.word()?;
    for _ in 0..comments.min(COMMENTS_MAX) {
        let comment = std::str::from_utf8(read.counted()?).ok()?;
        if let Some(value) = date_value(comment) {
            return written_time(value);
        }
    }
    None
}

/// The value of a Vorbis comment `comment` when it is a `DATE` tag, the key in any case.
fn date_value(comment: &str) -> Option<&str> {
    let (key, value) = comment.split_once('=')?;
    key.eq_ignore_ascii_case("DATE").then_some(value)
}

/// A read through a Vorbis comment block: little-endian words and strings each after its length.
struct Cursor<'a> {
    block: &'a [u8],
    /// Where the next read starts.
    at: usize,
}

impl<'a> Cursor<'a> {
    /// The next `len` bytes; `None` past the block's end.
    fn bytes(&mut self, len: u32) -> Option<&'a [u8]> {
        let end = self.at.checked_add(usize::try_from(len).ok()?)?;
        let part = self.block.get(self.at..end)?;
        self.at = end;
        Some(part)
    }

    /// The next little-endian 32-bit word.
    fn word(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }

    /// The bytes after the next word, as many as it says.
    fn counted(&mut self) -> Option<&'a [u8]> {
        let len = self.word()?;
        self.bytes(len)
    }
}

#[cfg(test)]
mod tests {
    use super::date_tag;

    /// A Vorbis comment block of `vendor` and `comments`.
    fn block(vendor: &str, comments: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        let len = |s: &str| u32::try_from(s.len()).expect("short").to_le_bytes();
        out.extend_from_slice(&len(vendor));
        out.extend_from_slice(vendor.as_bytes());
        out.extend_from_slice(&u32::try_from(comments.len()).expect("few").to_le_bytes());
        for c in comments {
            out.extend_from_slice(&len(c));
            out.extend_from_slice(c.as_bytes());
        }
        out
    }

    #[test]
    fn the_date_tag_is_found_in_any_case() {
        let tags = block("sw", &["TITLE=take", "date=2026-12-17T13:25:00"]);
        assert_eq!(date_tag(&tags).map(|t| t.get() / 1_000_000_000), Some(1_797_513_900));
        assert_eq!(date_tag(&block("sw", &["TITLE=take"])), None);
        let mut cut = block("sw", &["DATE=2026-12-17"]);
        cut.truncate(cut.len() - 3);
        assert_eq!(date_tag(&cut), None, "a comment cut short");
    }
}
