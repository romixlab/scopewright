//! The time a Broadcast WAV file says it was made: the origination date and time of its `bext` chunk (FILE-3); and
//! the creation date of a WAV file's `LIST` `INFO` chunk, its `ICRD` (FILE-4).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use sw_sound_files::written::{parse, written_time};
use ww_si::Nanos;
use ww_si::prefix::Nano;

/// Most chunks looked through before the file is taken to have no `bext` chunk.
const CHUNKS_MAX: u32 = 64;
/// Where the origination date starts in a `bext` chunk: after the description, originator and its reference.
const DATE_AT: usize = 256 + 32 + 32;
/// Bytes the origination date and time take: "yyyy-mm-dd" and "hh:mm:ss".
const STAMP_LEN: usize = 10 + 8;
/// Most bytes of an `ICRD` read: a date and time with a zone takes about 30.
const CREATED_MAX: u32 = 64;

/// The time the WAV file at `path` was made, in UTC since the Unix epoch, as its `bext` chunk says; `None` for a file
/// that is no WAV, has no `bext` chunk, or holds no date and time in it, or one before [DATED_FROM](sw_items::tape::DATED_FROM).
pub fn origination(path: &Path) -> Option<Nanos<i64>> {
    riff_times(path).bext
}

/// The times a WAV file says it was made, each where it says one.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RiffTimes {
    /// Its `bext` chunk's origination date and time.
    pub(crate) bext: Option<Nanos<i64>>,
    /// Its `LIST` `INFO` chunk's creation date (`ICRD`), with the time where it holds one, else at midnight.
    pub(crate) created: Option<Nanos<i64>>,
}

/// The times the WAV file at `path` says it was made, UTC since the Unix epoch; none for a file that is no WAV, and
/// none where a time is before [DATED_FROM](sw_items::tape::DATED_FROM).
pub(crate) fn riff_times(path: &Path) -> RiffTimes {
    let mut times = RiffTimes::default();
    let Ok(mut file) = File::open(path) else {
        return times;
    };
    let mut head = [0u8; 12];
    if file.read_exact(&mut head).is_err() || !(head.starts_with(b"RIFF") || head.starts_with(b"RF64")) || &head[8..] != b"WAVE" {
        return times;
    }
    for _ in 0..CHUNKS_MAX {
        let mut chunk = [0u8; 8];
        if file.read_exact(&mut chunk).is_err() {
            break;
        }
        let len = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        let Ok(at) = file.stream_position() else { break };
        if chunk.starts_with(b"bext") {
            times.bext = times.bext.or_else(|| stamp(&mut file, len));
        } else if chunk.starts_with(b"LIST") {
            times.created = times.created.or_else(|| created(&mut file, len));
        }
        // A chunk is padded to an even length.
        let next = at.saturating_add(u64::from(len)).saturating_add(u64::from(len & 1));
        if file.seek(SeekFrom::Start(next)).is_err() {
            break;
        }
    }
    RiffTimes {
        bext: times.bext.filter(sw_items::tape::is_date),
        created: times.created.filter(sw_items::tape::is_date),
    }
}

/// The creation date of the `LIST` chunk of `len` bytes at the file's position, when it is an `INFO` list holding an
/// `ICRD`.
fn created(file: &mut File, len: u32) -> Option<Nanos<i64>> {
    let mut form = [0u8; 4];
    file.read_exact(&mut form).ok()?;
    if &form != b"INFO" {
        return None;
    }
    let size = sub_chunk(file, *b"ICRD", len.checked_sub(4)?)?;
    let mut text = vec![0u8; usize::try_from(size.min(CREATED_MAX)).ok()?];
    file.read_exact(&mut text).ok()?;
    written_time(std::str::from_utf8(&text).ok()?)
}

/// The size of the first sub-chunk `id` among the `left` bytes of a list from the file's position, the file read to
/// its data; `None` when none of the first [CHUNKS_MAX] is.
fn sub_chunk(file: &mut File, id: [u8; 4], mut left: u32) -> Option<u32> {
    for _ in 0..CHUNKS_MAX {
        let mut sub = [0u8; 8];
        file.read_exact(&mut sub).ok()?;
        let size = u32::from_le_bytes([sub[4], sub[5], sub[6], sub[7]]);
        if sub.starts_with(&id) {
            return Some(size);
        }
        let padded = size.checked_add(size & 1)?;
        left = left.checked_sub(8)?.checked_sub(padded)?;
        file.seek(SeekFrom::Current(i64::from(padded))).ok()?;
        if left < 8 {
            return None;
        }
    }
    None
}

/// The time of the `bext` chunk of `len` bytes at the file's position.
fn stamp(file: &mut File, len: u32) -> Option<Nanos<i64>> {
    if usize::try_from(len).ok()? < DATE_AT + STAMP_LEN {
        return None;
    }
    file.seek(SeekFrom::Current(i64::try_from(DATE_AT).ok()?)).ok()?;
    let mut text = [0u8; STAMP_LEN];
    file.read_exact(&mut text).ok()?;
    let text = std::str::from_utf8(&text).ok()?;
    let (date, time) = text.split_at_checked(10)?;
    parse(date, time)?.to::<Nano, i64>()
}
