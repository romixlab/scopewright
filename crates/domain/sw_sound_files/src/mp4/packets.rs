//! The packets of a track, listed in several tables: how long each lasts, how long it is, how many stand together in a
//! chunk, and where each chunk is.

use super::CONTAINER;
use super::boxes::{Found, read_child};
use super::times::Times;
use crate::error::SoundFileError;
use crate::input::{Input, be32, be64};
use crate::table::{Listed, PACKETS_MAX, TABLE_MAX, Table};
use exact_units::units::{Cycle, Item, Sample};
use exact_units::{Bytes, Count, Index};

/// Bytes of a table of [PACKETS_MAX] entries with the counts before them.
const LIST_MAX: Bytes<u32> = Bytes::new(TABLE_MAX.get() + 16);
/// The error of a track without one of the tables.
const MISSING: SoundFileError = SoundFileError::header(CONTAINER, "a table of its packets is missing");

/// The tables of a track.
struct Tables {
    /// Runs of packets that last the same.
    times: Vec<u8>,
    lens: Vec<u8>,
    /// Runs of chunks with as many packets.
    chunks: Vec<u8>,
    places: Vec<u8>,
    /// Whether a place takes 64 bits.
    is_wide: bool,
}

/// The packets the tables in `table` list, which last as `times` says.
pub(super) fn read(input: &mut Input, table: Found, times: &Times) -> Result<Table, SoundFileError> {
    let (places, is_wide) = read_places(input, table)?;
    let mut named = |name| read_child(input, table, name, LIST_MAX)?.ok_or(MISSING);
    let tables = Tables {
        times: named(*b"stts")?,
        lens: named(*b"stsz")?,
        chunks: named(*b"stsc")?,
        places,
        is_wide,
    };
    tables.list(times, input.len())
}

/// The places of the chunks of packets in `table`, and whether one takes 64 bits.
fn read_places(input: &mut Input, table: Found) -> Result<(Vec<u8>, bool), SoundFileError> {
    if let Some(places) = read_child(input, table, *b"stco", LIST_MAX)? {
        return Ok((places, false));
    }
    let places = read_child(input, table, *b"co64", LIST_MAX)?.ok_or(MISSING)?;
    Ok((places, true))
}

/// How many packets there are.
struct Lengths {
    count: Count<Item, u32>,
    /// How long each is, where all are the same.
    same: Option<Bytes<u32>>,
}

/// How long the packets last, one after the other.
struct Lasting<'a> {
    runs: &'a [u8],
    /// Packets left of the run, and how long each lasts.
    run: (u32, u32),
}

impl Lasting<'_> {
    /// How long the next packet lasts, in ticks: none past the end of the table.
    fn next(&mut self) -> Option<Count<Cycle, u32>> {
        while self.run.0 == 0 {
            self.run = (be32(self.runs, 0)?, be32(self.runs, 4)?);
            self.runs = self.runs.get(8..)?;
        }
        self.run.0 -= 1;
        Some(Count::new(self.run.1))
    }
}

impl Tables {
    /// How many packets there are in a file of `len`, which holds no more bytes of them than that.
    fn count(&self, len: Bytes<u64>) -> Option<Lengths> {
        let (same, count) = (be32(&self.lens, 4)?, be32(&self.lens, 8)?);
        if same == 0 {
            let listed = self.lens.len().saturating_sub(12) / 4;
            return Some(Lengths { count: Count::new(count.min(listed as u32)), same: None });
        }
        let there = u64::from(count).min((len / u64::from(same)).get());
        Some(Lengths {
            count: Count::new(there.min(u64::from(PACKETS_MAX.get())) as u32),
            same: Some(Bytes::new(same)),
        })
    }

    /// The place of the chunk `index`.
    fn place(&self, index: Index<Item, u32>) -> Option<u64> {
        let places = self.places.get(8..)?;
        if self.is_wide {
            be64(places.chunks_exact(8).nth(index.get() as usize)?, 0)
        } else {
            be32(places.chunks_exact(4).nth(index.get() as usize)?, 0).map(u64::from)
        }
    }

    /// The run of chunks `index`: its first chunk, counted from 0, its packets a chunk, and which description they use.
    fn run(&self, index: Index<Item, u32>) -> Option<(Index<Item, u32>, u32, u32)> {
        let run = self.chunks.get(8..)?.chunks_exact(12).nth(index.get() as usize)?;
        let first = be32(run, 0)?.checked_sub(1)?;
        Some((Index::new(first), be32(run, 4)?, be32(run, 8)?))
    }

    /// The packets of a file of `len`.
    fn list(&self, times: &Times, len: Bytes<u64>) -> Result<Table, SoundFileError> {
        let wrong = || SoundFileError::header(CONTAINER, "a table of its packets is cut");
        let Lengths { count, same } = self.count(len).ok_or_else(wrong)?;
        let mut lasting = Lasting { runs: self.times.get(8..).unwrap_or_default(), run: (0, 0) };
        let mut packets = Vec::new();
        let (mut run, mut chunk) = (Index::new(0), Index::new(0));
        while packets.len() < count.get() as usize {
            let (Some(at), Some((_, in_chunk, description))) = (self.place(chunk), self.run(run)) else {
                break;
            };
            let mut at = at;
            for _ in 0..in_chunk {
                let index = packets.len();
                let packet_len = same.or_else(|| be32(&self.lens, index * 4 + 12).map(Bytes::new));
                let (Some(packet_len), true) = (packet_len, index < count.get() as usize) else {
                    break;
                };
                let Some(ticks) = lasting.next() else {
                    return Ok(Table::new(packets));
                };
                // the packets of another description are of another codec, or set up another way
                let is_own = description == 1;
                packets.push(Listed {
                    at: Bytes::new(at),
                    len: if is_own { packet_len } else { Bytes::new(0) },
                    samples: samples(ticks, times),
                });
                at = at.saturating_add(u64::from(packet_len.get()));
            }
            chunk += Count::new(1);
            let after = run + Count::new(1);
            if self.run(after).is_some_and(|(first, ..)| first <= chunk) {
                run = after;
            }
        }
        Ok(Table::new(packets))
    }
}

/// The samples of a packet that lasts `ticks`.
fn samples(ticks: Count<Cycle, u32>, times: &Times) -> Count<Sample, u32> {
    // a clock that does not count samples cannot say how many: each has as many as its codec gives
    if times.is_in_samples {
        Count::new(ticks.get())
    } else {
        times.samples
    }
}
