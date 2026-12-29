//! The frames of a FLAC file, found by their headers and checksums: no frame says how long it is.

use super::head::{HEAD_MAX, Info};
use crate::head::Damage;
use crate::input::Input;
use crate::packet::{Next, PacketSource, Place};
use exact_units::units::{Item, Sample};
use exact_units::{Bytes, Count, Index};
use std::collections::VecDeque;
use std::io;
use symphonia_core::checksum::Crc16Ansi;
use symphonia_core::io::Monitor as _;

/// Bytes read at once.
const READ_LEN: Bytes<u32> = Bytes::new(32 << 10);
/// Most bytes read for a frame before the step ends without one.
const LOOKED_MAX: Bytes<u32> = Bytes::new(1 << 20);
/// Most bytes of a frame: what a file can say of its longest.
const FRAME_MAX: usize = 16 << 20;
/// Most stretches between two headers kept while they make no whole frame.
const PARTS_MAX: usize = 4;
/// The frames whose length is averaged.
const AVERAGED: Count<Item, u32> = Count::new(4);

/// The frames of a file.
///
/// A frame goes from its header to the next one, and its checksum says whether that is all of it: what looks like a header
/// may be sound. So the stretches between headers are kept until some of them, one after the other, make a whole frame.
pub(crate) struct Frames {
    info: Info,
    /// Where the first one stands.
    from: Bytes<u64>,
    /// Where the bytes read next stand.
    at: Bytes<u64>,
    /// The bytes before them that may still be of a frame.
    bytes: Vec<u8>,
    /// The bytes of one read.
    read: Vec<u8>,
    /// The file ends with `bytes`.
    is_end: bool,
    /// Where in `bytes` the stretch begins whose end is looked for.
    start: usize,
    /// Where in `bytes` the search for it goes on.
    searched: usize,
    /// No header stands at `start`: one is looked for.
    is_lost: bool,
    /// The stretches before `start` that made no frame.
    parts: Vec<Part>,
    /// The lengths of the last frames.
    lens: VecDeque<usize>,
    /// The number of the last one.
    last: Option<u64>,
    /// The sample after it.
    reached: Index<Sample, u64>,
    /// A frame behind a hole, which is given after it.
    held: Option<(Place, Vec<u8>)>,
    /// What was read since something was given.
    looked: Bytes<u32>,
}

/// A stretch that begins with a header.
struct Part {
    /// Where in the bytes it begins.
    from: usize,
    /// The checksum from there on: 0 where a frame ends, for it ends with its own.
    crc: Crc16Ansi,
}

impl PacketSource for Frames {
    fn rewind(&mut self) {
        *self = Self::new(self.info, self.from);
    }

    // it reads one stretch after the other and keeps what it learned of each, so after an error it goes on
    fn next(&mut self, input: &mut Input, damage: &mut Damage, bytes: &mut Vec<u8>) -> io::Result<Next> {
        if let Some((place, held)) = self.held.take() {
            *bytes = held;
            return Ok(Next::Packet(place));
        }
        while self.looked < LOOKED_MAX {
            if let Some(end) = self.end_of_part() {
                if let Some(place) = self.take(end, bytes) {
                    self.looked = Bytes::new(0);
                    return Ok(self.give(place, damage, bytes));
                }
            } else if self.is_end {
                damage.is_cut |= self.info.samples.is_some_and(|samples| self.reached.get() < samples.get());
                return Ok(Next::End);
            } else {
                self.read(input)?;
            }
        }
        self.looked = Bytes::new(0);
        Ok(Next::Passed)
    }

    fn about(&self, _: Bytes<u64>) -> Option<Count<Sample, u64>> {
        None
    }
}

impl Frames {
    /// The frames of a file that says `info`, the first one at `from`.
    pub(super) fn new(info: Info, from: Bytes<u64>) -> Self {
        Self {
            info,
            from,
            at: from,
            bytes: Vec::new(),
            read: Vec::new(),
            is_end: false,
            start: 0,
            searched: 0,
            is_lost: true,
            parts: Vec::new(),
            lens: VecDeque::new(),
            last: None,
            reached: Index::new(0),
            held: None,
            looked: Bytes::new(0),
        }
    }

    /// Gives the frame `bytes`, which belongs at `place`: after a word on the hole before it, where there is one.
    fn give(&mut self, place: Place, damage: &mut Damage, bytes: &mut Vec<u8>) -> Next {
        let is_hole = place.first > self.reached;
        let end = place.first.get().saturating_add(u64::from(place.samples.get()));
        self.reached = Index::new(end.max(self.reached.get()));
        if is_hole {
            damage.lose();
            self.held = Some((place, core::mem::take(bytes)));
            return Next::Passed;
        }
        Next::Packet(place)
    }

    /// Reads the next bytes.
    fn read(&mut self, input: &mut Input) -> io::Result<()> {
        input.read_once(self.at, READ_LEN, &mut self.read)?;
        self.drop_used();
        let len = self.read.len();
        self.is_end = len < READ_LEN.get() as usize;
        self.at = Bytes::new(self.at.get().saturating_add(len as u64));
        self.looked += Bytes::new(len as u32);
        self.bytes.extend_from_slice(&self.read);
        Ok(())
    }

    /// Drops the bytes that are of no frame any more, once they are most of those kept.
    fn drop_used(&mut self) {
        let used = self.parts.first().map_or(self.start, |part| part.from);
        if used < self.bytes.len() / 2 {
            return;
        }
        self.bytes.drain(..used);
        self.start -= used;
        self.searched = self.searched.saturating_sub(used);
        for part in &mut self.parts {
            part.from -= used;
        }
    }

    /// Where the stretch from `start` on ends: at the next header, or with the file. None where more bytes must say it, or
    /// nothing is left.
    fn end_of_part(&mut self) -> Option<usize> {
        if self.is_lost {
            let from = self.start.max(self.searched);
            let Some((at, _)) = self.info.find(&self.bytes, from, None, self.is_end) else {
                self.searched = self.bytes.len().saturating_sub(HEAD_MAX - 1).max(from);
                self.start = self.searched;
                return None;
            };
            self.is_lost = false;
            self.start = at;
            self.searched = at;
        }
        let from = self.searched.max(self.start + 1);
        if let Some((at, _)) = self.info.find(&self.bytes, from, self.last, self.is_end) {
            self.searched = at;
            return Some(at);
        }
        if self.is_end {
            return (self.start < self.bytes.len()).then_some(self.bytes.len());
        }
        self.searched = self.bytes.len().saturating_sub(HEAD_MAX - 1).max(from);
        if self.searched - self.start > FRAME_MAX {
            // no frame is so long: whatever comes next begins anew
            self.is_lost = true;
            self.start = self.searched;
            self.parts.clear();
            self.lens.clear();
            self.last = None;
        }
        None
    }

    /// Takes the stretch from `start` to `end`: into `out` and with its place where it ends a whole frame, else among those
    /// kept.
    fn take(&mut self, end: usize, out: &mut Vec<u8>) -> Option<Place> {
        let from = core::mem::replace(&mut self.start, end);
        let bytes = self.bytes.get(from..end).unwrap_or_default();
        self.parts.push(Part { from, crc: Crc16Ansi::new(0) });
        for part in &mut self.parts {
            part.crc.process_buf_bytes(bytes);
        }
        let is_whole = |part: &&Part| part.crc.crc() == 0;
        // one of its own first, then the longest
        let whole = self.parts.last().filter(is_whole).or_else(|| self.parts.iter().find(is_whole));
        let frame = whole.and_then(|part| self.bytes.get(part.from..end));
        let Some((frame, head)) = frame.and_then(|frame| Some((frame, self.info.head(frame)?))) else {
            self.prune(end);
            return None;
        };
        out.clear();
        out.extend_from_slice(frame);
        self.parts.clear();
        self.lens.push_back(out.len());
        if self.lens.len() > AVERAGED.get() as usize {
            self.lens.pop_front();
        }
        self.last = Some(head.number);
        Some(Place { first: head.first, samples: head.samples })
    }

    /// Drops the first of the stretches kept, which end at `end`, where it can begin no frame any more: it is longer than one
    /// may be, or than 4 times the last ones, or too many follow it.
    fn prune(&mut self, end: usize) {
        let Some(first) = self.parts.first().filter(|_| self.parts.len() > 1) else {
            return;
        };
        let len = end - first.from;
        let len_max = self.info.frame_max.map_or(FRAME_MAX, |max| max.get() as usize);
        let average = self.lens.iter().sum::<usize>().checked_div(self.lens.len());
        if len > len_max || average.is_some_and(|average| len > average * 4) || self.parts.len() > PARTS_MAX {
            self.parts.remove(0);
        }
    }
}
