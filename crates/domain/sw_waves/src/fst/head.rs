//! What a file has beside its changes: where its blocks are, the unit of its times, its scopes and signals.

use super::file::{Failure, File, Store, Stretch};
use super::names::{self, Names};
use super::unpack::{gzip, lz4};
use super::{BLOCK_HEAD, LENGTH, TWO_LENGTHS, kind};
use crate::bytes::{Cursor, Fault};
use crate::signals::{Signals, count};
use crate::time::Step;
use core::fmt;
use std::collections::BTreeSet;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// Most blocks of a file.
const BLOCKS_MAX: usize = 1 << 18;
/// Most signals of a file, those with a second name counted once.
const WIDTHS_MAX: u64 = 1 << 24;
/// Most bytes of their widths.
const WIDTHS_BYTES_MAX: Bytes<u64> = Bytes::new(64 << 20);
/// Most bytes of the names and scopes.
const NAMES_MAX: Bytes<u64> = Bytes::new(128 << 20);
/// Most bytes of the table of the pauses that are looked at.
const PAUSES_MAX: Bytes<u64> = Bytes::new(1 << 20);
/// The bytes of a header up to the last one that is read.
const HEADER: u64 = 321;
/// The bytes of a header between two things that are read: counts that the blocks say too, and the writer with the date.
const HEADER_COUNTS: Bytes<u64> = Bytes::new(40);
const HEADER_TEXTS: Bytes<u64> = Bytes::new(248);

/// Why a file does not read. Each is a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FstError {
    /// It does not begin as such a file.
    Other,
    /// It has no names: the simulation that writes it has not ended, or was stopped.
    Unfinished,
    /// Something in it cannot be, and what.
    Damaged(&'static str),
    /// Its times count in ten to the power of this many seconds.
    Step(i8),
    /// It has more of something than is read at once: what, and how many.
    TooMany(&'static str, u64),
    /// A block has more bytes of changes of the signals that are taken in than this.
    Crowded(Bytes<u64>),
}

impl fmt::Display for FstError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Other => f.write_str("The file does not begin as FST files do."),
            Self::Unfinished => f.write_str(
                "The file has no list of its signals, which is written when the simulation ends. So it was stopped before, or it \
                 still runs.",
            ),
            Self::Damaged(what) => write!(f, "The {what} of the file are damaged."),
            Self::Step(exponent) => write!(
                f,
                "The file counts its times in 10 to the power of {exponent} seconds. Steps from a femtosecond to 10,000 seconds are read."
            ),
            Self::TooMany(what, most) => write!(f, "The file has too many {what}: at most {most} are read."),
            Self::Crowded(most) => write!(
                f,
                "A block of the file has more than {} MiB of changes of the signals that are taken in. Pick fewer scopes.",
                most.get() >> 20
            ),
        }
    }
}

impl core::error::Error for FstError {}

/// A block of changes.
#[derive(Debug, Clone, Copy)]
pub(super) struct Block {
    pub(super) kind: u8,
    /// Where its bytes begin, behind its length.
    pub(super) at: u64,
    pub(super) end: u64,
}

/// Where the blocks of a file are.
#[derive(Debug, Default)]
struct Blocks {
    header: Option<Block>,
    widths: Option<Block>,
    names: Option<Block>,
    pauses: Option<Block>,
    changes: Vec<Block>,
    /// The whole file, packed.
    packed: Option<Block>,
    unknown: Count<Item, u64>,
    /// The last block is not whole.
    is_cut: bool,
}

/// What the header says.
#[derive(Debug)]
struct Header {
    step: Step,
    /// Whether real numbers have their highest byte first.
    is_big: bool,
    zero: i64,
}

/// A file whose signals are known and whose changes are not read.
#[derive(Debug)]
pub struct Head {
    pub(super) store: Store,
    pub(super) blocks: Vec<Block>,
    pub(super) widths: Vec<u32>,
    pub(super) is_big: bool,
    pub(super) is_cut: bool,
    pub(super) pauses: Count<Item, u64>,
    names: Names,
    step: Step,
    zero: i64,
}

impl Head {
    /// The step of the times.
    pub fn step(&self) -> Step {
        self.step
    }

    /// The signals that the file defines.
    pub fn signals(&self) -> &Signals {
        &self.names.signals
    }

    /// How many places outside of the changes are damaged and passed over.
    pub fn damaged(&self) -> Count<Item, u64> {
        self.names.damaged
    }

    /// The time that the simulation calls zero, where that is not the zero of the file, in steps.
    pub fn zero(&self) -> Option<i64> {
        (self.zero != 0).then_some(self.zero)
    }
}

/// Reads everything but the changes of `file`, which has `size` bytes. The scopes at the paths `picks` are taken in; all
/// without a pick.
///
/// # Errors
///
/// [Failure] where the bytes do not come, or are no such file.
pub async fn open<F: File>(file: &mut F, size: Bytes<u64>, picks: BTreeSet<String>) -> Result<Head, Failure<F::Error>> {
    let (store, blocks) = found(file, size).await?;
    let header = blocks.header.ok_or(FstError::Other)?;
    let Header { step, is_big, zero } = header_of(&store.bytes(file, header.at, HEADER.min(header.end - header.at)).await?)?;
    let (mut names, widths) = defined(file, &store, &blocks, picks).await?;
    names.signals.settle(step);
    let pauses = match blocks.pauses {
        Some(block) => pauses(&store.bytes(file, block.at, PAUSES_MAX.get().min(block.end - block.at)).await?),
        None => Count::new(0),
    };
    Ok(Head {
        store,
        blocks: blocks.changes,
        widths,
        is_big,
        is_cut: blocks.is_cut,
        pauses,
        names,
        step,
        zero,
    })
}

/// Finds the blocks of `file`, which has `size` bytes, and unpacks it first where it is packed as a whole.
async fn found<F: File>(file: &mut F, size: Bytes<u64>) -> Result<(Store, Blocks), Failure<F::Error>> {
    let mut store = Store::new(size);
    let mut blocks = blocks(file, &store).await?;
    if let Some(packed) = blocks.packed {
        store.unpack_whole(file, (packed.at + LENGTH.get(), packed.end)).await?;
        blocks = self::blocks(file, &store).await?;
    }
    Ok((store, blocks))
}

/// Reads the scopes and signals, and the width of each signal.
async fn defined<F: File>(
    file: &mut F,
    store: &Store,
    blocks: &Blocks,
    picks: BTreeSet<String>,
) -> Result<(Names, Vec<u32>), Failure<F::Error>> {
    let (Some(widths), Some(names)) = (blocks.widths, blocks.names) else {
        return Err(FstError::Unfinished.into());
    };
    let widths = widths_of(file, store, widths).await?;
    let entries = entries(file, store, names).await?;
    let mut names = names::read(&entries, &widths, picks)?;
    names.damaged = Count::new(names.damaged.get().saturating_add(blocks.unknown.get()));
    Ok((names, widths))
}

/// Goes from block to block.
async fn blocks<F: File>(file: &mut F, store: &Store) -> Result<Blocks, Failure<F::Error>> {
    let mut blocks = Blocks::default();
    let mut at = 0;
    while at < store.size().get() {
        let left = store.size().get() - at;
        if left < BLOCK_HEAD.get() {
            blocks.is_cut = true;
            break;
        }
        let head = store.bytes(file, at, BLOCK_HEAD.get()).await?;
        let mut cursor = Cursor::new(&head);
        let (Ok(kind), Ok(length)) = (cursor.byte(), cursor.long()) else {
            break;
        };
        // a length of nothing stands until the block is whole
        if length < LENGTH.get() || length >= left {
            blocks.is_cut = true;
            break;
        }
        let end = at + 1 + length;
        blocks.add(Block { kind, at: at + BLOCK_HEAD.get(), end }, store.is_unpacked())?;
        at = end;
    }
    Ok(blocks)
}

impl Blocks {
    fn add(&mut self, block: Block, is_unpacked: bool) -> Result<(), FstError> {
        match block.kind {
            kind::HEADER => self.header = Some(block),
            kind::WIDTHS => self.widths = Some(block),
            kind::NAMES_GZIP | kind::NAMES_LZ4 | kind::NAMES_LZ4_TWICE => self.names = Some(block),
            kind::PAUSES => self.pauses = Some(block),
            kind::CHANGES | kind::CHANGES_ALIASED | kind::CHANGES_SIGNED => {
                if self.changes.len() >= BLOCKS_MAX {
                    return Err(FstError::TooMany("blocks of changes", BLOCKS_MAX as u64));
                }
                self.changes.push(block);
            }
            kind::PACKED if !is_unpacked && block.end - block.at > LENGTH.get() => self.packed = Some(block),
            kind::SKIPPED => {}
            _ => count(&mut self.unknown),
        }
        Ok(())
    }
}

/// The numbers of a header: the exponent of the step, a known real number as the writer has it, and the time that is zero.
fn header_numbers(bytes: &[u8]) -> Result<(i8, [u8; 8], i64), Fault> {
    let mut cursor = Cursor::new(bytes);
    // the first and the last time, which the blocks of changes say too
    cursor.take(TWO_LENGTHS)?;
    let number = cursor.array()?;
    cursor.take(HEADER_COUNTS)?;
    let [exponent] = cursor.array()?;
    cursor.take(HEADER_TEXTS)?;
    let zero = cursor.long()?;
    Ok((i8::from_be_bytes([exponent]), number, zero.cast_signed()))
}

/// Reads the header.
fn header_of(bytes: &[u8]) -> Result<Header, FstError> {
    let (exponent, number, zero) = header_numbers(bytes).ok().ok_or(FstError::Damaged("first bytes"))?;
    // the writer puts Euler's number there, to show how its machine has real numbers
    let is_big = number == core::f64::consts::E.to_be_bytes();
    if !is_big && number != core::f64::consts::E.to_le_bytes() {
        return Err(FstError::Damaged("first bytes"));
    }
    let step = Step::of_exponent(exponent).ok_or(FstError::Step(exponent))?;
    Ok(Header { step, is_big, zero })
}

/// Reads the width of each signal.
async fn widths_of<F: File>(file: &mut F, store: &Store, block: Block) -> Result<Vec<u32>, Failure<F::Error>> {
    const WHAT: &str = "widths of signals";
    let head = store.bytes(file, block.at, TWO_LENGTHS.get().min(block.end - block.at)).await?;
    let mut cursor = Cursor::new(&head);
    let (Ok(unpacked), Ok(count)) = (cursor.long(), cursor.long()) else {
        return Err(FstError::Damaged(WHAT).into());
    };
    if count > WIDTHS_MAX {
        return Err(FstError::TooMany("signals", WIDTHS_MAX).into());
    }
    let at = block.at + head.len() as u64;
    let stretch = Stretch {
        at,
        length: block.end - at,
        unpacked,
        what: WHAT,
        bytes_max: WIDTHS_BYTES_MAX,
    };
    let bytes = store.unpack(file, stretch).await?;
    let mut cursor = Cursor::new(&bytes);
    let mut widths = Vec::new();
    for _ in 0..count {
        let width = cursor.varint().ok().and_then(|width| u32::try_from(width).ok());
        widths.push(width.ok_or(FstError::Damaged(WHAT))?);
    }
    Ok(widths)
}

/// Unpacks the scopes and names.
async fn entries<F: File>(file: &mut F, store: &Store, block: Block) -> Result<Vec<u8>, Failure<F::Error>> {
    const WHAT: &str = "names";
    let too_many = || FstError::TooMany("bytes of names", NAMES_MAX.get());
    if block.end - block.at > NAMES_MAX.get() {
        return Err(too_many().into());
    }
    let bytes = store.bytes(file, block.at, block.end - block.at).await?;
    let mut cursor = Cursor::new(&bytes);
    let fits = |length: u64| usize::try_from(length).ok().filter(|_| length <= NAMES_MAX.get()).ok_or_else(too_many);
    let length = fits(cursor.long().ok().ok_or(FstError::Damaged(WHAT))?)?;
    let entries = match block.kind {
        kind::NAMES_GZIP => gzip(cursor.rest(), length),
        kind::NAMES_LZ4 => lz4(cursor.rest(), length),
        _ => {
            let once = fits(cursor.varint().ok().ok_or(FstError::Damaged(WHAT))?)?;
            lz4(cursor.rest(), once).and_then(|once| lz4(&once, length))
        }
    };
    Ok(entries.ok_or(FstError::Damaged(WHAT))?)
}

/// How many times the simulation stopped writing, as the table `bytes` says: each time it stopped or went on, whether it
/// writes from then on.
fn pauses(bytes: &[u8]) -> Count<Item, u64> {
    let mut cursor = Cursor::new(bytes);
    let mut pauses = Count::new(0);
    let Ok(changes) = cursor.varint() else { return pauses };
    for _ in 0..changes {
        let (Ok(writes), Ok(_)) = (cursor.byte(), cursor.varint()) else {
            break;
        };
        if writes == 0 {
            count(&mut pauses);
        }
    }
    pauses
}

#[cfg(test)]
mod tests {
    use super::{FstError, header_of, pauses};

    #[test]
    fn a_header_says_the_step_and_how_numbers_stand() {
        let header = |number: [u8; 8], exponent: i8| {
            let mut bytes = [0; 321];
            bytes[16..24].copy_from_slice(&number);
            bytes[64] = exponent.cast_unsigned();
            bytes[320] = 7;
            bytes
        };
        let number = core::f64::consts::E;
        let big = header_of(&header(number.to_be_bytes(), -12)).expect("it reads");
        assert!(big.is_big && big.zero == 7);
        assert!(!header_of(&header(number.to_le_bytes(), 0)).expect("it reads").is_big);
        assert_eq!(header_of(&header(number.to_le_bytes(), -18)).err(), Some(FstError::Step(-18)));
        assert!(matches!(header_of(&header([1; 8], -9)), Err(FstError::Damaged(_))));
        assert!(matches!(header_of(&header(number.to_le_bytes(), -9)[..300]), Err(FstError::Damaged(_))));
    }

    #[test]
    fn a_pause_is_counted_where_the_writing_stops() {
        assert_eq!(pauses(&[3, 0, 10, 1, 0x85, 1, 0, 4]).get(), 2);
        assert_eq!(pauses(&[0xff, 0xff, 3, 0, 10]).get(), 1, "a count that is not there");
    }
}
