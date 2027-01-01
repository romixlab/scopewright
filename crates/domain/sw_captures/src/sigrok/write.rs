//! The samples of a session file, chunk after chunk, on the tracks of their channels.

use super::{ANALOG_UNIT, Bits, PACKED_PIECE, Parts, Samples};
use crate::lane::Lane;
use crate::recording::{Channels, tick};
use crate::told::Told;
use crate::zip::{Entry, FILE_HEAD_LEN, Unpacker, ZipError};
use eventfull_reader_module::api::RestOwned;
use eventfull_reader_module::{Recording, Result as ReadResult};
use sw_capture::Tick;
use sw_pcap::share_read;
use ww_si::units::Sample;
use ww_si::{Bytes, Count, Index};
use ww_tape::TrackNum;

/// Where samples go.
enum Target<'a> {
    /// To the lane, each channel from its bit.
    Lane(&'a Bits),
    /// To the curve with this number.
    Curve(TrackNum),
}

impl Target<'_> {
    /// Writes the samples that are whole with these `bytes`.
    async fn push(&self, out: &mut Recording<'_>, samples: &mut Samples, bytes: &[u8]) -> ReadResult<()> {
        match self {
            Self::Lane(bits) => {
                let mut levels = Vec::new();
                samples.feed(bytes, |sample| bits.spread(sample, &mut levels));
                Lane::push(out, &levels).await
            }
            Self::Curve(track) => {
                let mut volts = Vec::with_capacity(bytes.len() / 4 + 1);
                samples.feed(bytes, |sample| volts.extend(sample.first_chunk().copied().map(f32::from_le_bytes)));
                out.samples(*track, &volts).await
            }
        }
    }

    async fn lose(&self, out: &mut Recording<'_>, lost: Count<Sample, u64>) -> ReadResult<()> {
        match self {
            Self::Lane(_) => Lane::lose(out, lost).await,
            Self::Curve(track) if lost.get() > 0 => out.gap(*track, lost.get()).await,
            Self::Curve(_) => Ok(()),
        }
    }
}

/// The file that is read, and how far.
struct Source<'r> {
    out: Recording<'r>,
    size: Bytes<u64>,
    /// The packed bytes read, and all there are to read.
    read: Bytes<u64>,
    all: Bytes<u64>,
    told: Told,
}

/// The packed bytes of an entry, which are read piece by piece.
struct Packed {
    /// Where the bytes that are not read yet begin.
    at: Bytes<u64>,
    /// How many they are.
    left: Bytes<u64>,
    piece: Vec<u8>,
    /// How many bytes of the piece are unpacked.
    used: usize,
}

impl Packed {
    /// The bytes of the piece that are not unpacked yet.
    fn unused(&self) -> &[u8] {
        self.piece.get(self.used..).unwrap_or_default()
    }

    /// Whether the piece is used up, and not the last one.
    fn wants_more(&self) -> bool {
        self.used == self.piece.len() && self.left.get() > 0
    }
}

/// Writes the samples of `parts` on the tracks of `channels`.
pub(super) async fn write((out, size): (Recording<'_>, Bytes<u64>), channels: &Channels, parts: &Parts) -> ReadResult<RestOwned> {
    let logic = parts.logic.as_ref().filter(|_| Lane::is_wanted(&out));
    let curves = channels.curves.iter().zip(&parts.analogs).filter(|(curve, _)| out.wants(curve.number));
    let curves: Vec<_> = curves.collect();
    let wanted = logic.iter().map(|(_, _, chunks)| chunks).chain(curves.iter().map(|(_, chunks)| *chunks));
    let all = wanted
        .flat_map(|chunks| &chunks.entries)
        .fold(0, |sum: u64, entry| sum.saturating_add(entry.packed_len.get()));
    let mut source = Source {
        out,
        size,
        read: Bytes::new(0),
        all: Bytes::new(all),
        told: Told::default(),
    };
    if let (Some(lane), Some((bits, unit, chunks))) = (&channels.lane, logic) {
        let mut samples = Samples::new(*unit, lane.samples);
        source.chunks(&Target::Lane(bits), &mut samples, &chunks.entries).await?;
    }
    if let Some(lane) = &channels.lane {
        let end = tick(Tick(0), lane.period, Index::new(lane.samples.get()));
        lane.mark(&mut source.out, (Tick(0), end)).await?;
    }
    for (curve, chunks) in curves {
        let mut samples = Samples::new(ANALOG_UNIT, curve.samples);
        source.chunks(&Target::Curve(curve.number), &mut samples, &chunks.entries).await?;
    }
    source.out.finish().await?;
    Ok(source.told.rest())
}

impl Source<'_> {
    /// Writes the samples in `entries`, which follow each other.
    async fn chunks(&mut self, target: &Target<'_>, samples: &mut Samples, entries: &[Entry]) -> ReadResult<()> {
        for entry in entries {
            match self.chunk(target, samples, entry).await? {
                (_, Ok(())) => {}
                (_, Err(ZipError::Sum)) => self.told.doubt(format!("The checksum of {} is wrong, so its samples may be too.", entry.name)),
                (left, Err(error)) => {
                    self.told.left_out(format!("{} is not read to its end, as {error}.", entry.name));
                    target.lose(&mut self.out, samples.lose(left)).await?;
                }
            }
        }
        Ok(())
    }

    /// Writes the samples in `entry`. Gives the unpacked bytes that are missing, and why they are.
    async fn chunk(&mut self, target: &Target<'_>, samples: &mut Samples, entry: &Entry) -> ReadResult<(Bytes<u64>, Result<(), ZipError>)> {
        let (mut unpacker, mut packed) = match self.open(entry).await? {
            Ok(opened) => opened,
            Err(error) => return Ok((entry.len, Err(error))),
        };
        let mut piece = Vec::new();
        loop {
            self.refill(&mut packed).await?;
            let taken = match unpacker.step(packed.unused(), &mut piece) {
                Ok(taken) => taken.get(),
                Err(error) => return Ok((unpacker.left(), Err(error))),
            };
            packed.used += taken as usize;
            target.push(&mut self.out, samples, &piece).await?;
            self.out.rest(Some(share_read((self.read, self.all)))).await;
            let is_still = taken == 0 && piece.is_empty();
            if is_still && !packed.wants_more() {
                return Ok((unpacker.left(), unpacker.finish()));
            }
        }
    }

    /// What unpacks `entry`, and its packed bytes, of which none is read yet.
    async fn open(&mut self, entry: &Entry) -> ReadResult<Result<(Unpacker, Packed), ZipError>> {
        let unpacker = match entry.unpacker() {
            Ok(unpacker) => unpacker,
            Err(error) => return Ok(Err(error)),
        };
        let first = self.first_byte(entry).await?;
        Ok(first.map(|at| (unpacker, Packed { at, left: entry.packed_len, piece: Vec::new(), used: 0 })))
    }

    /// Reads the next piece of `packed` once the one before is used up.
    async fn refill(&mut self, packed: &mut Packed) -> ReadResult<()> {
        if packed.wants_more() {
            let next = packed.left.min(PACKED_PIECE);
            (packed.piece, packed.used) = (self.out.bytes(packed.at.get(), next.get()).await?, 0);
            packed.at = packed.at.saturating_add(next);
            packed.left = packed.left.saturating_sub(next);
            self.read = self.read.saturating_add(next);
        }
        Ok(())
    }

    /// Where the packed bytes of `entry` begin, when all of them lie in the file.
    async fn first_byte(&mut self, entry: &Entry) -> ReadResult<Result<Bytes<u64>, ZipError>> {
        let ends_in_file = |at: u64, len: u64| at.checked_add(len).is_some_and(|end| end <= self.size.get());
        if !ends_in_file(entry.at.get(), FILE_HEAD_LEN.get()) {
            return Ok(Err(ZipError::Damaged));
        }
        let head = self.out.bytes(entry.at.get(), FILE_HEAD_LEN.get()).await?;
        let first = entry.first_byte(&head);
        let first = first.and_then(|first| {
            let is_in = ends_in_file(first.get(), entry.packed_len.get());
            is_in.then_some(first).ok_or(ZipError::Damaged)
        });
        Ok(first)
    }
}
