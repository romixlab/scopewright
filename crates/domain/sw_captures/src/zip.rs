//! The files in a ZIP file: where they lie, and their bytes unpacked piece by piece.
//!
//! The reader is this crate's own. The `zip` crate takes memory for as many entries as the file says it has, and reads by
//! itself where the reader contract hands over the bytes. Nothing here reads: each step says where the next bytes lie.

use core::fmt;
use flate2::{Crc, Decompress, FlushDecompress, Status};
use ww_si::units::Entry as EntryUnit;
use ww_si::{Bytes, Count};

/// Most files that are looked at.
pub const ENTRIES_MAX: Count<EntryUnit, u32> = Count::new(1 << 17);
/// Most bytes of the directory.
pub const DIRECTORY_MAX: Bytes<u64> = Bytes::new(16 << 20);
/// Most unpacked bytes that one step gives.
pub const UNPACKED_STEP_MAX: Bytes<u32> = Bytes::new(256 << 10);

/// The mark and the bytes of the end of the directory, without the comment that may follow.
const END: (&[u8], usize) = (b"PK\x05\x06", 22);
/// The most a comment has.
const COMMENT_LEN_MAX: usize = u16::MAX as usize;
/// The place of the longer end, right before the end: its mark and its bytes.
const LONG_END_PLACE: (&[u8], usize) = (b"PK\x06\x07", 20);
/// The mark and the bytes of the longer end.
const LONG_END: (&[u8], usize) = (b"PK\x06\x06", 56);
/// The mark and the bytes of an entry of the directory, without its name.
const ENTRY: (&[u8], usize) = (b"PK\x01\x02", 46);
/// The mark and the bytes before a file, without its name.
const FILE: (&[u8], usize) = (b"PK\x03\x04", 30);
/// The number of the field that holds lengths of more than 32 bits.
const LONG_FIELD: u16 = 1;

/// Most bytes at the end of a file in which its directory is told.
pub const TAIL_MAX: Bytes<u64> = Bytes::new((LONG_END_PLACE.1 + END.1 + COMMENT_LEN_MAX) as u64);
/// The bytes of the longer end.
pub const LONG_END_LEN: Bytes<u64> = Bytes::new(LONG_END.1 as u64);
/// The bytes before a file that tell where it begins.
pub const FILE_HEAD_LEN: Bytes<u64> = Bytes::new(FILE.1 as u64);

/// Why a ZIP file, or a file in it, does not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZipError {
    /// It has no directory.
    NoDirectory,
    /// Its directory is cut or damaged.
    Damaged,
    /// It has more files than are looked at.
    TooMany,
    /// A file in it needs a password.
    Locked,
    /// A file in it is packed in this way, which is not read.
    Packed(u16),
    /// What a file in it unpacks to is damaged.
    Unpacked,
    /// The checksum of a file in it is another.
    Sum,
}

impl fmt::Display for ZipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDirectory => f.write_str("the file is no whole ZIP file: the list of its parts at its end is missing"),
            Self::Damaged => f.write_str("the list of the parts of the ZIP file is damaged"),
            Self::TooMany => write!(f, "the ZIP file has more than {} parts", ENTRIES_MAX.get()),
            Self::Locked => f.write_str("it needs a password"),
            Self::Packed(way) => write!(f, "it is packed in a way that is not read (number {way})"),
            Self::Unpacked => f.write_str("its packed bytes are damaged"),
            Self::Sum => f.write_str("its checksum is wrong"),
        }
    }
}

impl core::error::Error for ZipError {}

/// Where the directory lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Directory {
    /// Its first byte in the file.
    pub at: Bytes<u64>,
    /// Its bytes.
    pub len: Bytes<u64>,
    /// How many entries it says it has.
    pub entries: Count<EntryUnit, u64>,
}

/// What the end of a file tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Where the directory lies.
    Here(Directory),
    /// That [LONG_END_LEN] bytes at this place tell it, for [long_end].
    Long(Bytes<u64>),
}

/// What `tail`, the last bytes of a file, at most [TAIL_MAX], tell of its directory.
///
/// # Errors
///
/// [ZipError] when it is no ZIP file, or the directory is too long.
pub fn end(tail: &[u8]) -> Result<End, ZipError> {
    let is_end = |at: &usize| {
        let comment = u16_at(tail, at + END.1 - 2).map(usize::from);
        has(tail, *at, END.0) && comment.is_some_and(|len| at + END.1 + len == tail.len())
    };
    let at = (0..tail.len()).rev().find(is_end).ok_or(ZipError::NoDirectory)?;
    let entries = u16_at(tail, at + 10).ok_or(ZipError::Damaged)?;
    let (len, first) = u32_at(tail, at + 12).zip(u32_at(tail, at + 16)).ok_or(ZipError::Damaged)?;
    let is_long = entries == u16::MAX || len == u32::MAX || first == u32::MAX;
    let place = at.checked_sub(LONG_END_PLACE.1).filter(|place| has(tail, *place, LONG_END_PLACE.0));
    if let Some(place) = place.filter(|_| is_long) {
        return u64_at(tail, place + 8).map(|at| End::Long(Bytes::new(at))).ok_or(ZipError::Damaged);
    }
    directory((first.into(), len.into()), entries.into()).map(End::Here)
}

/// Where the directory lies, as `bytes` at the place [End::Long] named tell.
///
/// # Errors
///
/// [ZipError] when they tell nothing, or the directory is too long.
pub fn long_end(bytes: &[u8]) -> Result<Directory, ZipError> {
    if !has(bytes, 0, LONG_END.0) {
        return Err(ZipError::Damaged);
    }
    let number = |at| u64_at(bytes, at).ok_or(ZipError::Damaged);
    directory((number(48)?, number(40)?), number(32)?)
}

fn directory((at, len): (u64, u64), entries: u64) -> Result<Directory, ZipError> {
    if entries > u64::from(ENTRIES_MAX.get()) || len > DIRECTORY_MAX.get() {
        return Err(ZipError::TooMany);
    }
    Ok(Directory {
        at: Bytes::new(at),
        len: Bytes::new(len),
        entries: Count::new(entries),
    })
}

/// One file, still packed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its name.
    pub name: String,
    /// Its bytes once unpacked, as the directory says.
    pub len: Bytes<u64>,
    /// Its packed bytes.
    pub packed_len: Bytes<u64>,
    /// Where the bytes before it begin: [FILE_HEAD_LEN] of them, for [Entry::first_byte].
    pub at: Bytes<u64>,
    is_locked: bool,
    method: u16,
    sum: u32,
}

/// The entries of a directory with these `bytes`, in its order.
///
/// # Errors
///
/// [ZipError::Damaged] when they are cut, or others than it says.
pub fn entries(directory: &Directory, bytes: &[u8]) -> Result<Vec<Entry>, ZipError> {
    let mut entries = Vec::new();
    let mut at = 0;
    for _ in 0..directory.entries.get() {
        let (entry, len) = entry(bytes.get(at..).unwrap_or_default()).ok_or(ZipError::Damaged)?;
        entries.push(entry);
        at += len;
    }
    Ok(entries)
}

/// The entry that `rest` begins with, and its bytes.
fn entry(rest: &[u8]) -> Option<(Entry, usize)> {
    if !has(rest, 0, ENTRY.0) {
        return None;
    }
    let [name_len, extra_len, comment_len] = three([28, 30, 32], |at| u16_at(rest, at))?.map(usize::from);
    let name_end = ENTRY.1 + name_len;
    let extra_end = name_end + extra_len;
    let len = extra_end + comment_len;
    // the last of them ends where the name begins
    let mut numbers = three([24, 20, 42], |at| u32_at(rest, at))?.map(u64::from);
    lengthen(&mut numbers, rest.get(name_end..extra_end)?)?;
    let [unpacked, packed, at] = numbers.map(Bytes::new);
    let entry = Entry {
        name: String::from_utf8_lossy(rest.get(ENTRY.1..name_end)?).into_owned(),
        len: unpacked,
        packed_len: packed,
        at,
        is_locked: u16_at(rest, 8)? & 1 == 1,
        method: u16_at(rest, 10)?,
        sum: u32_at(rest, 16)?,
    };
    Some((entry, len))
}

/// What `read` gives at three places; `None` where one of them gives nothing.
fn three<T>([a, b, c]: [usize; 3], read: impl Fn(usize) -> Option<T>) -> Option<[T; 3]> {
    Some([read(a)?, read(b)?, read(c)?])
}

/// Takes the numbers of more than 32 bits from the field for them: those the entry has no room for, in this order.
fn lengthen(numbers: &mut [u64; 3], mut extra: &[u8]) -> Option<()> {
    while let Some((kind, len)) = u16_at(extra, 0).zip(u16_at(extra, 2)) {
        let end = 4 + usize::from(len);
        let Some(field) = extra.get(4..end) else { break };
        extra = extra.get(end..).unwrap_or_default();
        if kind != LONG_FIELD {
            continue;
        }
        let long = numbers.iter_mut().filter(|number| **number == u64::from(u32::MAX));
        for (place, number) in long.enumerate() {
            *number = u64_at(field, place * 8)?;
        }
        break;
    }
    Some(())
}

impl Entry {
    /// Where its packed bytes begin, by the `head` that lies at [Entry::at].
    ///
    /// # Errors
    ///
    /// [ZipError::Damaged] when no file begins there.
    pub fn first_byte(&self, head: &[u8]) -> Result<Bytes<u64>, ZipError> {
        let lens = u16_at(head, 26).zip(u16_at(head, 28)).filter(|_| has(head, 0, FILE.0));
        let (name, extra) = lens.ok_or(ZipError::Damaged)?;
        let before = FILE_HEAD_LEN.get() + u64::from(name) + u64::from(extra);
        self.at.get().checked_add(before).map(Bytes::new).ok_or(ZipError::Damaged)
    }

    /// Unpacks it.
    ///
    /// # Errors
    ///
    /// [ZipError] when it needs a password or is packed in an unknown way.
    pub fn unpacker(&self) -> Result<Unpacker, ZipError> {
        if self.is_locked {
            return Err(ZipError::Locked);
        }
        let way = match self.method {
            0 => None,
            8 => Some(Box::new(Decompress::new(false))),
            way => return Err(ZipError::Packed(way)),
        };
        Ok(Unpacker {
            way,
            left: self.len,
            sum: self.sum,
            counted: Crc::new(),
            is_over: false,
        })
    }
}

/// Unpacks one file. It gives never more bytes than the directory says the file has.
#[derive(Debug)]
pub struct Unpacker {
    /// How it is packed; `None` where it is not.
    way: Option<Box<Decompress>>,
    /// The bytes still to come.
    left: Bytes<u64>,
    sum: u32,
    counted: Crc,
    /// Whether its packed bytes said that they are over.
    is_over: bool,
}

impl Unpacker {
    /// The bytes that are still to come.
    pub fn left(&self) -> Bytes<u64> {
        self.left
    }

    /// Unpacks some of `packed` into `out`, which then holds at most [UNPACKED_STEP_MAX] bytes, and says how many bytes of
    /// `packed` that took. To be called until it takes none and gives none.
    ///
    /// # Errors
    ///
    /// [ZipError::Unpacked] when they are damaged, or more come out than the file says it has.
    pub fn step(&mut self, packed: &[u8], out: &mut Vec<u8>) -> Result<Bytes<u32>, ZipError> {
        let most = UNPACKED_STEP_MAX.get();
        out.clear();
        let taken = match &mut self.way {
            None => {
                let piece = packed.get(..most as usize).unwrap_or(packed);
                out.extend_from_slice(piece);
                piece.len() as u64
            }
            Some(_) if self.is_over => 0,
            Some(inflate) => {
                out.reserve_exact(most as usize);
                let before = inflate.total_in();
                let status = inflate.decompress_vec(packed, out, FlushDecompress::None);
                let status = status.map_err(|_damage| ZipError::Unpacked)?;
                self.is_over = status == Status::StreamEnd;
                inflate.total_in() - before
            }
        };
        self.counted.update(out);
        let left = self.left.get().checked_sub(out.len() as u64).ok_or(ZipError::Unpacked)?;
        self.left = Bytes::new(left);
        // one step takes no more than a piece of the file, which is far below 32 bits
        u32::try_from(taken).map(Bytes::new).map_err(|_long| ZipError::Unpacked)
    }

    /// Ends the file.
    ///
    /// # Errors
    ///
    /// [ZipError::Unpacked] when bytes are missing, [ZipError::Sum] when all are there and some are others.
    pub fn finish(&self) -> Result<(), ZipError> {
        if self.left.get() > 0 {
            Err(ZipError::Unpacked)
        } else if self.counted.sum() != self.sum {
            Err(ZipError::Sum)
        } else {
            Ok(())
        }
    }
}

/// Whether `mark` stands at `at`.
fn has(bytes: &[u8], at: usize, mark: &[u8]) -> bool {
    bytes.get(at..).is_some_and(|rest| rest.starts_with(mark))
}

fn array<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..)?.first_chunk::<N>().copied()
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    array(bytes, at).map(u16::from_le_bytes)
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    array(bytes, at).map(u32::from_le_bytes)
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    array(bytes, at).map(u64::from_le_bytes)
}
