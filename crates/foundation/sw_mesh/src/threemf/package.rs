//! The package a 3MF file is: a ZIP file, of which only the files that are asked for are unpacked.
//!
//! The reader is this crate's own: the `zip` crate takes memory for as many entries as the file says it has.

use crate::MeshError;
use crate::raw::{u16_at, u32_at, u64_at};
use exact_units::Bytes;
use flate2::Crc;
use flate2::read::DeflateDecoder;
use std::io::{ErrorKind, Read as _};

/// Most files in a package.
const ENTRIES_MAX: u32 = 4096;
/// The end of the directory: its mark, and its bytes without the comment that may follow.
const END: (&[u8], usize) = (b"PK\x05\x06", 22);
/// The most a comment has.
const COMMENT_LEN_MAX: usize = u16::MAX as usize;
/// The place of the longer end, right before the end: its mark and its bytes.
const LONG_END_PLACE: (&[u8], usize) = (b"PK\x06\x07", 20);
/// The mark of the longer end.
const LONG_END: &[u8] = b"PK\x06\x06";
/// The mark and the bytes of an entry of the directory, without its name.
const ENTRY: (&[u8], usize) = (b"PK\x01\x02", 46);
/// The mark and the bytes before a file, without its name.
const FILE: (&[u8], usize) = (b"PK\x03\x04", 30);
/// The number of the field that holds lengths of more than 32 bits.
const LONG_FIELD: u16 = 1;

const CUT: MeshError = MeshError::Cut("the package");

/// One file of a package, still packed.
#[derive(Debug, Clone)]
struct Entry {
    name: String,
    is_locked: bool,
    method: u16,
    sum: u32,
    packed_len: u64,
    len: u64,
    at: u64,
}

/// A package.
#[derive(Debug)]
pub(super) struct Package<'b> {
    bytes: &'b [u8],
    entries: Vec<Entry>,
    /// How many more bytes may be unpacked.
    left: u64,
    most: Bytes<u64>,
}

impl<'b> Package<'b> {
    /// Reads the directory of `bytes`; its files unpack to at most `most` bytes together.
    pub(super) fn new(bytes: &'b [u8], most: Bytes<u64>) -> Result<Self, MeshError> {
        let (entries, mut at) = directory(bytes)?;
        if entries > u64::from(ENTRIES_MAX) {
            return Err(MeshError::TooMany { what: "files in the package", most: ENTRIES_MAX });
        }
        let mut package = Self { bytes, entries: Vec::new(), left: most.get(), most };
        for _ in 0..entries {
            let (entry, len) = entry(bytes, at)?;
            package.entries.push(entry);
            at += len;
        }
        Ok(package)
    }

    /// Unpacks the file at `path`, whatever the size of its letters; none where there is no such file.
    pub(super) fn file(&mut self, path: &str) -> Result<Option<Vec<u8>>, MeshError> {
        let path = path.trim_start_matches('/');
        let Some(entry) = self.entries.iter().find(|entry| entry.name.trim_start_matches('/').eq_ignore_ascii_case(path)) else {
            return Ok(None);
        };
        if entry.is_locked {
            return Err(MeshError::Unsupported("a password".to_owned()));
        }
        // the stated length may be a lie, so it is not trusted below: the bytes that come out are counted
        let too_long = MeshError::TooLong { what: "the package, unpacked,", most: self.most };
        if entry.len > self.left {
            return Err(too_long);
        }
        let packed = packed(self.bytes, entry).ok_or(CUT)?;
        let mut bytes = Vec::new();
        let read = match entry.method {
            0 => packed.take(self.left.saturating_add(1)).read_to_end(&mut bytes),
            8 => DeflateDecoder::new(packed).take(self.left.saturating_add(1)).read_to_end(&mut bytes),
            method => return Err(MeshError::Unsupported(format!("way {method} of packing"))),
        };
        read.map_err(|source| MeshError::File { name: entry.name.clone(), source })?;
        self.left = self.left.checked_sub(bytes.len() as u64).ok_or(too_long)?;
        let mut sum = Crc::new();
        sum.update(&bytes);
        if bytes.len() as u64 != entry.len || sum.sum() != entry.sum {
            let source = std::io::Error::new(ErrorKind::InvalidData, "its checksum or its length is wrong");
            return Err(MeshError::File { name: entry.name.clone(), source });
        }
        Ok(Some(bytes))
    }
}

/// How many entries the directory has, and where it begins.
fn directory(bytes: &[u8]) -> Result<(u64, usize), MeshError> {
    let not_there = MeshError::expected("a package (ZIP)");
    let from = bytes.len().saturating_sub(END.1 + COMMENT_LEN_MAX);
    let tail = bytes.get(from..).unwrap_or_default();
    let is_end = |at: &usize| {
        let comment = u16_at(tail, at + END.1 - 2).map(usize::from);
        tail.get(*at..).is_some_and(|rest| rest.starts_with(END.0)) && comment.is_some_and(|len| at + END.1 + len == tail.len())
    };
    let end = from + (0..tail.len()).rev().find(is_end).ok_or(not_there)?;
    let (entries, at) = u16_at(bytes, end + 10).zip(u32_at(bytes, end + 16)).ok_or(CUT)?;
    if entries != u16::MAX && at != u32::MAX {
        return Ok((entries.into(), at as usize));
    }
    let Some(place) = end.checked_sub(LONG_END_PLACE.1).filter(|at| has(bytes, *at, LONG_END_PLACE.0)) else {
        return Ok((entries.into(), at as usize));
    };
    let long = u64_at(bytes, place + 8)
        .and_then(|at| usize::try_from(at).ok())
        .filter(|at| has(bytes, *at, LONG_END))
        .ok_or(CUT)?;
    // the mark is there, so these sums stay far from the end of numbers
    let (entries, at) = u64_at(bytes, long + 32).zip(u64_at(bytes, long + 48)).ok_or(CUT)?;
    Ok((entries, usize::try_from(at).ok().ok_or(CUT)?))
}

/// Whether `mark` stands at `at`.
fn has(bytes: &[u8], at: usize, mark: &[u8]) -> bool {
    bytes.get(at..).is_some_and(|rest| rest.starts_with(mark))
}

/// The entry of the directory at `at`, and its length.
fn entry(bytes: &[u8], at: usize) -> Result<(Entry, usize), MeshError> {
    let rest = bytes.get(at..).filter(|rest| rest.starts_with(ENTRY.0)).ok_or(CUT)?;
    let head = rest.first_chunk::<{ ENTRY.1 }>().ok_or(CUT)?;
    let short = |at| u16_at(head, at).unwrap_or_default();
    let long = |at| u32_at(head, at).unwrap_or_default();
    let [name_len, extra_len, comment_len] = [28, 30, 32].map(|at| usize::from(short(at)));
    let extra_at = ENTRY.1 + name_len;
    let (name, extra) = rest.get(ENTRY.1..extra_at).zip(rest.get(extra_at..extra_at + extra_len)).ok_or(CUT)?;
    let mut entry = Entry {
        name: String::from_utf8_lossy(name).into_owned(),
        is_locked: short(8) & 1 == 1,
        method: short(10),
        sum: long(16),
        packed_len: long(20).into(),
        len: long(24).into(),
        at: long(42).into(),
    };
    lengthen(&mut entry, extra)?;
    Ok((entry, extra_at + extra_len + comment_len))
}

/// Takes the lengths of more than 32 bits from the field for them: those the entry has no room for, in this order.
fn lengthen(entry: &mut Entry, mut extra: &[u8]) -> Result<(), MeshError> {
    while let Some((kind, len)) = u16_at(extra, 0).zip(u16_at(extra, 2)) {
        let Some(field) = extra.get(4..4 + usize::from(len)) else {
            return Ok(());
        };
        extra = extra.get(4 + usize::from(len)..).unwrap_or_default();
        if kind != LONG_FIELD {
            continue;
        }
        let mut at = 0;
        for number in [&mut entry.len, &mut entry.packed_len, &mut entry.at] {
            if *number == u64::from(u32::MAX) {
                *number = u64_at(field, at).ok_or(CUT)?;
                at += 8;
            }
        }
    }
    Ok(())
}

/// The packed bytes of an entry; none where they are not there.
fn packed<'b>(bytes: &'b [u8], entry: &Entry) -> Option<&'b [u8]> {
    let rest = bytes.get(usize::try_from(entry.at).ok()?..).filter(|rest| rest.starts_with(FILE.0))?;
    let from = FILE.1 + usize::from(u16_at(rest, 26)?) + usize::from(u16_at(rest, 28)?);
    rest.get(from..)?.get(..usize::try_from(entry.packed_len).ok()?)
}
