//! The chunks of a stream as levels, each sample at its number.

use crate::{ChunkFault, raw};
use core::fmt;
use std::collections::VecDeque;
use ww_logic_analyzer::{Encoding, Level, RawChunkOwned, RawLayout, SampleRange, StreamChunkOwned, TransitionsChunkOwned};
use ww_si::units::{Channel, Item, Sample};
use ww_si::{Count, Index};

/// Most that waits for a channel that is behind: the edges and the chunks of the others, or the levels of raw chunks.
pub const WAITING_MAX: Count<Item, u32> = Count::new(1 << 20);
/// Most samples given at once, so that a quiet stretch does not fill the memory.
const WINDOW_MAX: u64 = 4096;
/// How much of [WAITING_MAX] a chunk takes beside its edges: about the memory it takes itself.
const PIECE_WEIGHT: usize = 8;
/// The samples after which the index of a device begins at 0 again.
const WRAP: u64 = 1 << 32;

/// Why a chunk of a stream is not taken. The stream ends there, as what follows would stand at a wrong time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamFault {
    /// The chunk is none, or does not follow the one before it.
    Chunk(ChunkFault),
    /// The transitions are of a channel that is not streamed.
    Channel(Index<Channel, u8>),
    /// The chunk has another encoding than the one asked for.
    Encoding,
    /// This channel is so far behind that no more of the others is kept, by its place in the stream.
    Behind(Index<Channel, u8>),
}

impl fmt::Display for StreamFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Chunk(fault) => write!(f, "{fault}"),
            Self::Channel(channel) => write!(f, "the device gave channel {}, which is not streamed", channel.get()),
            Self::Encoding => f.write_str("the device gave a chunk of another encoding than asked for"),
            Self::Behind(channel) => write!(f, "the device gave too much before channel {} went on", channel.get()),
        }
    }
}

impl core::error::Error for StreamFault {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Chunk(fault) => Some(fault),
            Self::Channel(_) | Self::Encoding | Self::Behind(_) => None,
        }
    }
}

impl From<ChunkFault> for StreamFault {
    fn from(fault: ChunkFault) -> Self {
        Self::Chunk(fault)
    }
}

/// How far the chunks of one source came: all channels together in raw words, one channel in transitions.
///
/// Samples are counted on over the wrap of the device's index. A count and the index agree in their low 32 bits.
#[derive(Debug, Clone, Default)]
struct Reached {
    /// The sample after the last taken; `None` before the first chunk.
    to: Option<u64>,
    /// The chunks lost since, of all sources.
    lost: u64,
    /// The chunks taken, and the samples in them.
    chunks: u64,
    samples: Count<Sample, u64>,
}

impl Reached {
    /// The number of the sample with the index `first`, where the next chunk begins. The stream began at the sample
    /// `origin`, and its lost chunks were of so many `sources`.
    fn number(&self, first: Index<Sample, u32>, origin: u64, sources: usize) -> Result<u64, ChunkFault> {
        let Some(to) = self.to else {
            // the index is that of a sample near the origin, before it or after it
            let after = first.get().wrapping_sub(origin as u32).cast_signed();
            return Ok(origin.saturating_add_signed(i64::from(after)));
        };
        let ahead = u64::from(first.get().wrapping_sub(to as u32));
        let mean = self.samples.get() / self.chunks.max(1);
        let expected = self.lost.saturating_mul(mean) / (sources as u64).max(1);
        let farthest = if self.lost == 0 { 0 } else { expected.saturating_add(WRAP / 2) };
        if ahead > farthest {
            return Err(ChunkFault::Begins { asked: Index::new(to as u32), got: first });
        }
        // of the samples with this index, the one nearest to where so many lost chunks lead
        let turns = (farthest - ahead) / WRAP;
        Ok(to.saturating_add(ahead).saturating_add(turns.saturating_mul(WRAP)))
    }

    /// Takes a chunk of `samples` from the sample `from` on. Returns the sample after its last.
    fn take(&mut self, from: u64, samples: Count<Sample, u32>) -> u64 {
        let to = from.saturating_add(u64::from(samples.get()));
        self.to = Some(to);
        self.lost = 0;
        self.chunks = self.chunks.saturating_add(1);
        self.samples = self.samples.saturating_add(Count::new(u64::from(samples.get())));
        to
    }
}

/// What one chunk says of a channel.
#[derive(Debug, Clone)]
struct Piece {
    from: u64,
    to: u64,
    /// The level at the next sample to give.
    is_high: bool,
    /// The edges not given yet.
    edges: VecDeque<u64>,
    /// How much of [WAITING_MAX] it takes.
    weight: usize,
}

/// A channel of transitions.
#[derive(Debug, Clone, Default)]
struct Toggling {
    reached: Reached,
    pieces: VecDeque<Piece>,
}

/// The chunks that wait, in either encoding.
#[derive(Debug, Clone)]
enum Waiting {
    Raw {
        /// The bits of a word.
        width: u32,
        reached: Reached,
        /// The levels of each chunk after the number of its first sample.
        chunks: VecDeque<(u64, Vec<bool>)>,
    },
    Transitions(Vec<Toggling>),
}

/// The levels of a stream: [take](Self::take) takes a chunk, [lost](Self::lost) that some are missing, and
/// [levels](Self::levels) gives what is known of all channels, each sample with its number from the stream's first.
///
/// A sample a chunk was lost of is never given: the number of the next one is that much higher.
#[derive(Debug, Clone)]
pub struct StreamLevels {
    channels: usize,
    waiting: Waiting,
    /// How much of [WAITING_MAX] is taken.
    weight: usize,
    /// The first sample of the first chunk, as [Reached] counts; `None` before it.
    origin: Option<u64>,
    /// The next sample to give.
    next: u64,
}

impl StreamLevels {
    /// The levels of so many `channels` in `encoding`, their raw words of the `layout` the device set.
    ///
    /// # Errors
    ///
    /// [StreamFault] when the words have no bit for each channel, or for an encoding of a newer version.
    pub fn new(encoding: Encoding, layout: RawLayout, channels: usize) -> Result<Self, StreamFault> {
        let waiting = match encoding {
            Encoding::Raw => Waiting::Raw {
                width: raw::width_of(layout, channels)?,
                reached: Reached::default(),
                chunks: VecDeque::new(),
            },
            Encoding::Transitions => Waiting::Transitions(vec![Toggling::default(); channels]),
            _ => return Err(StreamFault::Encoding),
        };
        Ok(Self { channels, waiting, weight: 0, origin: None, next: 0 })
    }

    /// So many `chunks` are missing before the next one.
    pub fn lost(&mut self, chunks: Count<Item, u64>) {
        let add = |reached: &mut Reached| reached.lost = reached.lost.saturating_add(chunks.get());
        match &mut self.waiting {
            Waiting::Raw { reached, .. } => add(reached),
            Waiting::Transitions(all) => all.iter_mut().for_each(|channel| add(&mut channel.reached)),
        }
    }

    /// Takes the next `chunk`. Give out its [levels](Self::levels) before the next one, as only so many wait.
    ///
    /// # Errors
    ///
    /// [StreamFault] when it does not follow those before it or is none; nothing is taken then.
    pub fn take(&mut self, chunk: &StreamChunkOwned) -> Result<(), StreamFault> {
        match chunk {
            StreamChunkOwned::Raw(chunk) => self.take_raw(chunk),
            StreamChunkOwned::Transitions(chunk) => self.take_transitions(chunk),
            _ => Err(StreamFault::Encoding),
        }
    }

    /// The number the stream begins at when its first chunk begins at `first`.
    ///
    /// It leaves a whole turn of the index below, for the channels that begin before that chunk.
    fn origin(&self, first: Index<Sample, u32>) -> u64 {
        self.origin.unwrap_or(WRAP + u64::from(first.get()))
    }

    fn begin(&mut self, origin: u64) {
        if self.origin.is_none() {
            self.origin = Some(origin);
            self.next = origin;
        }
    }

    fn take_raw(&mut self, chunk: &RawChunkOwned) -> Result<(), StreamFault> {
        let (origin, channels) = (self.origin(chunk.first), self.channels);
        let Waiting::Raw { width, reached, chunks } = &mut self.waiting else {
            return Err(StreamFault::Encoding);
        };
        let from = reached.number(chunk.first, origin, 1)?;
        let mut levels = Vec::new();
        let all = SampleRange { first: chunk.first, count: chunk.samples };
        raw::levels(chunk, all, (*width, channels), &mut levels)?;
        let weight = self.weight.saturating_add(levels.len());
        if weight > WAITING_MAX.get() as usize {
            return Err(StreamFault::Behind(Index::new(0)));
        }
        reached.take(from, chunk.samples);
        chunks.push_back((from, levels));
        self.weight = weight;
        self.begin(origin);
        Ok(())
    }

    fn take_transitions(&mut self, chunk: &TransitionsChunkOwned) -> Result<(), StreamFault> {
        let (origin, channels) = (self.origin(chunk.from), self.channels);
        let Waiting::Transitions(all) = &mut self.waiting else {
            return Err(StreamFault::Encoding);
        };
        let at = usize::from(chunk.channel.get());
        let channel = all.get(at).ok_or(StreamFault::Channel(chunk.channel))?;
        let from = channel.reached.number(chunk.from, origin, channels)?;
        let (samples, edges) = edges_of(chunk, from)?;
        let weight = edges.len() + PIECE_WEIGHT;
        let waits = self.weight.saturating_add(weight);
        if waits > WAITING_MAX.get() as usize {
            return Err(StreamFault::Behind(farthest_behind(all)));
        }
        if let Some(channel) = all.get_mut(at) {
            let to = channel.reached.take(from, samples);
            let is_high = matches!(chunk.level, Level::High);
            channel.pieces.push_back(Piece { from, to, is_high, edges, weight });
        }
        self.weight = waits;
        self.begin(origin);
        Ok(())
    }

    /// Puts levels known of all channels in place of what `levels` holds, all channels of one sample before those of the
    /// next. Returns the number of their first sample; `None` once another chunk is needed.
    pub fn levels(&mut self, levels: &mut Vec<bool>) -> Option<Index<Sample, u64>> {
        levels.clear();
        let origin = self.origin?;
        let first = match &mut self.waiting {
            Waiting::Raw { chunks, .. } => {
                let (from, held) = chunks.pop_front()?;
                self.weight -= held.len();
                *levels = held;
                from
            }
            Waiting::Transitions(all) => {
                let known = known(all, self.next, &mut self.weight);
                let (from, to) = known?;
                let to = to.min(from.saturating_add(WINDOW_MAX));
                fill(all, (from, to), levels);
                self.next = to;
                from
            }
        };
        Some(Index::new(first - origin))
    }
}

/// The samples of `chunk`, which begins at the sample `from`, and the numbers of its edges.
fn edges_of(chunk: &TransitionsChunkOwned, from: u64) -> Result<(Count<Sample, u32>, VecDeque<u64>), ChunkFault> {
    let first = chunk.from.get();
    let samples = chunk.scanned_to.get().wrapping_sub(first);
    if samples == 0 {
        return Err(ChunkFault::Empty);
    }
    // one that ends before it begins looks as if it went on for most of a turn
    if u64::from(samples) > WRAP / 2 {
        return Err(ChunkFault::Past { to: chunk.scanned_to });
    }
    let (mut edges, mut last) = (VecDeque::new(), 0);
    for edge in chunk.edges.iter() {
        let after = edge.get().wrapping_sub(first);
        // the level at the first sample is stated, so no edge lies there
        if after <= last || after >= samples {
            return Err(ChunkFault::Edge { at: *edge });
        }
        last = after;
        edges.push_back(from.saturating_add(u64::from(after)));
    }
    Ok((Count::new(samples), edges))
}

/// The channel known to the lowest sample.
fn farthest_behind(all: &[Toggling]) -> Index<Channel, u8> {
    let lowest = (0_u8..).zip(all).min_by_key(|(_, channel)| channel.reached.to);
    Index::new(lowest.map_or(0, |(at, _)| at))
}

/// The first stretch from the sample `next` on that every channel is known in. What lies before it is let go, and its
/// `weight` with it.
fn known(all: &mut [Toggling], mut next: u64, weight: &mut usize) -> Option<(u64, u64)> {
    loop {
        for channel in all.iter_mut() {
            while let Some(done) = channel.pieces.pop_front_if(|piece| piece.to <= next) {
                *weight -= done.weight;
            }
        }
        let mut stretch = (next, u64::MAX);
        for channel in all.iter() {
            let piece = channel.pieces.front()?;
            stretch = (stretch.0.max(piece.from), stretch.1.min(piece.to));
        }
        if stretch.0 < stretch.1 {
            return Some(stretch);
        }
        // a hole of one channel reaches past what is known of another
        next = stretch.0;
    }
}

/// Appends the levels of the samples `from..to`, which the first piece of each channel holds.
fn fill(all: &mut [Toggling], (from, to): (u64, u64), levels: &mut Vec<bool>) {
    let (channels, samples) = (all.len(), (to - from) as usize);
    levels.resize(samples * channels, false);
    for (place, channel) in all.iter_mut().enumerate() {
        let Some(piece) = channel.pieces.front_mut() else { continue };
        let mut row = levels.iter_mut().skip(place).step_by(channels);
        let mut at = from;
        while at < to {
            // edges in a stretch that was skipped count all the same
            while piece.edges.pop_front_if(|edge| *edge <= at).is_some() {
                piece.is_high = !piece.is_high;
            }
            let until = piece.edges.front().map_or(to, |edge| to.min(*edge));
            let is_high = piece.is_high;
            row.by_ref().take((until - at) as usize).for_each(|level| *level = is_high);
            at = until;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;
    use ww_si::Fixed;

    fn raw(first: u32, words: &[u8]) -> StreamChunkOwned {
        StreamChunkOwned::Raw(RawChunkOwned {
            first: Index::new(first),
            samples: Count::new(words.len() as u32),
            data: MaxLen::new(words.to_vec()).expect("short"),
        })
    }

    fn edges(channel: u8, is_high: bool, (from, to): (u32, u32), edges: &[u32]) -> StreamChunkOwned {
        StreamChunkOwned::Transitions(TransitionsChunkOwned {
            channel: Index::new(channel),
            level: if is_high { Level::High } else { Level::Low },
            from: Index::new(from),
            scanned_to: Index::new(to),
            edges: edges.iter().map(|at| Index::new(*at)).collect(),
        })
    }

    fn stream(encoding: Encoding, channels: usize) -> StreamLevels {
        StreamLevels::new(encoding, RawLayout { width: Fixed::new(8) }, channels).expect("a stream")
    }

    /// Takes `chunk`; the stretches it gives, each with the number of its first sample and a digit for each level.
    fn told(stream: &mut StreamLevels, chunk: &StreamChunkOwned) -> Vec<(u64, String)> {
        stream.take(chunk).expect("it follows");
        let (mut all, mut levels) = (Vec::new(), Vec::new());
        while let Some(first) = stream.levels(&mut levels) {
            all.push((first.get(), levels.iter().map(|high| if *high { '1' } else { '0' }).collect()));
        }
        all
    }

    fn one(first: u64, levels: &str) -> Vec<(u64, String)> {
        vec![(first, levels.to_owned())]
    }

    #[test]
    fn raw_words_count_on_over_the_wrap_of_the_index() {
        let mut stream = stream(Encoding::Raw, 2);
        assert_eq!(told(&mut stream, &raw(u32::MAX - 1, &[1, 2])), one(0, "1001"));
        assert_eq!(told(&mut stream, &raw(0, &[3])), one(2, "11"));
        assert_eq!(told(&mut stream, &raw(1, &[0])), one(3, "00"));
    }

    #[test]
    fn a_lost_chunk_leaves_its_samples_out() {
        let mut stream = stream(Encoding::Raw, 1);
        assert_eq!(told(&mut stream, &raw(7, &[1, 1])), one(0, "11"));
        stream.lost(Count::new(1));
        assert_eq!(told(&mut stream, &raw(11, &[0, 1])), one(4, "01"));
        assert_eq!(told(&mut stream, &raw(13, &[1])), one(6, "1"), "what follows is in order again");
    }

    #[test]
    fn a_loss_longer_than_a_turn_of_the_index_is_counted_by_its_chunks() {
        let mut stream = stream(Encoding::Raw, 1);
        assert_eq!(told(&mut stream, &raw(0, &[1; 512])).len(), 1);
        // 2^23 chunks of 512 samples are one whole turn
        stream.lost(Count::new((1 << 23) + 1));
        let after = told(&mut stream, &raw(1024, &[1]));
        assert_eq!(after, one((1 << 32) + 1024, "1"));
    }

    #[test]
    fn a_chunk_out_of_order_is_refused_and_changes_nothing() {
        let mut stream = stream(Encoding::Raw, 1);
        told(&mut stream, &raw(8, &[1, 1]));
        let begins = |got| Err(StreamFault::Chunk(ChunkFault::Begins { asked: Index::new(10), got: Index::new(got) }));
        assert_eq!(stream.take(&raw(12, &[1])), begins(12), "no loss was said");
        assert_eq!(stream.take(&raw(8, &[1, 1])), begins(8), "the same again");
        stream.lost(Count::new(1));
        assert_eq!(stream.take(&raw(9, &[1])), begins(9), "a loss leads forward alone");
        assert_eq!(told(&mut stream, &raw(12, &[1])), one(4, "1"));
        assert_eq!(stream.take(&edges(0, true, (13, 14), &[])), Err(StreamFault::Encoding));
    }

    #[test]
    fn the_slowest_channel_holds_the_others_back() {
        let mut stream = stream(Encoding::Transitions, 2);
        assert!(told(&mut stream, &edges(0, false, (4, 12), &[6, 7])).is_empty());
        assert_eq!(told(&mut stream, &edges(1, true, (4, 8), &[7])), one(0, "01011100"));
        assert_eq!(told(&mut stream, &edges(1, false, (8, 14), &[11])), one(4, "00000001"));
        assert_eq!(told(&mut stream, &edges(0, true, (12, 13), &[])), one(8, "11"));
    }

    #[test]
    fn a_channel_has_no_level_from_a_loss_to_its_next_chunk() {
        let mut stream = stream(Encoding::Transitions, 2);
        assert!(told(&mut stream, &edges(0, false, (0, 4), &[])).is_empty());
        assert_eq!(told(&mut stream, &edges(1, true, (0, 4), &[])), one(0, "01010101"));
        stream.lost(Count::new(1));
        // the first channel goes on, with an edge while the second one is not known
        assert!(told(&mut stream, &edges(0, false, (4, 10), &[5])).is_empty());
        assert_eq!(told(&mut stream, &edges(1, false, (8, 10), &[9])), one(8, "1011"));
    }

    #[test]
    fn a_hole_past_what_the_other_channel_knows_waits_for_it() {
        let mut stream = stream(Encoding::Transitions, 2);
        told(&mut stream, &edges(0, true, (0, 4), &[]));
        told(&mut stream, &edges(1, true, (0, 4), &[]));
        stream.lost(Count::new(2));
        assert!(told(&mut stream, &edges(0, true, (8, 10), &[])).is_empty());
        assert!(
            told(&mut stream, &edges(1, false, (12, 14), &[])).is_empty(),
            "samples 8 to 11 have one level of two"
        );
        assert_eq!(told(&mut stream, &edges(0, false, (10, 14), &[13])), one(12, "0010"));
    }

    #[test]
    fn a_channel_that_never_comes_ends_the_stream_before_the_memory_is_full() {
        let mut stream = stream(Encoding::Transitions, 2);
        let fault = (0..=WAITING_MAX.get()).find_map(|at| stream.take(&edges(0, true, (at, at + 1), &[])).err());
        assert_eq!(fault, Some(StreamFault::Behind(Index::new(1))));
    }

    #[test]
    fn transitions_that_are_none_are_refused() {
        let stream = stream(Encoding::Transitions, 1);
        let of = |chunk: StreamChunkOwned| stream.clone().take(&chunk).expect_err("a fault");
        assert_eq!(of(edges(1, true, (0, 1), &[])), StreamFault::Channel(Index::new(1)));
        assert_eq!(of(edges(0, true, (3, 3), &[])), ChunkFault::Empty.into());
        assert_eq!(of(edges(0, true, (3, 2), &[])), ChunkFault::Past { to: Index::new(2) }.into());
        for edge in [&[3][..], &[5, 5], &[6, 4], &[8]] {
            let fault = of(edges(0, true, (3, 8), edge));
            assert!(matches!(fault, StreamFault::Chunk(ChunkFault::Edge { .. })), "{edge:?}: {fault}");
        }
    }

    #[test]
    fn a_long_quiet_stretch_comes_in_windows() {
        let mut stream = stream(Encoding::Transitions, 1);
        stream.take(&edges(0, true, (0, 1 << 31), &[])).expect("it follows");
        let mut levels = Vec::new();
        assert_eq!(stream.levels(&mut levels), Some(Index::new(0)));
        assert_eq!(stream.levels(&mut levels), Some(Index::new(WINDOW_MAX)));
        assert!(levels.len() as u64 == WINDOW_MAX && levels.iter().all(|high| *high));
    }
}
