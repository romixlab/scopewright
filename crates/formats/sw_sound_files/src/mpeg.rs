//! MP3 files: frames that follow each other, each with a header, maybe after tags and before others.

use crate::coded::{Codec, Coded, Kept, decoder};
use crate::error::SoundFileError;
use crate::head::{Damage, Encoding, Ends, Head};
use crate::id3;
use crate::input::{Input, be16, be32, field};
use crate::opened::Opened;
use crate::packet::{Next, PacketSource, Place};
use crate::tags::Tags;
use core::num::{NonZeroU16, NonZeroU32};
use eventfull_sound::SoundShape;
use exact_units::units::{Item, Sample};
use exact_units::{Bytes, Count, Index};
use std::io;

const CONTAINER: &str = "MP3";
/// Most bytes searched in one step for a frame, and in all for the first.
const SEARCH_MAX: Bytes<u32> = Bytes::new(64 << 10);
/// Most bytes of a frame.
const FRAME_MAX: Bytes<u32> = Bytes::new(2881);
/// Samples the decoder itself is late by.
const DECODER_DELAY: Count<Sample, u64> = Count::new(529);
/// What tags at the end of a file begin with.
const TAILS: [&[u8]; 3] = [b"TAG", b"APETAGEX", b"LYRICSBEGIN"];

/// The versions of MPEG a frame is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Version {
    One,
    Two,
    /// 2.5, of no standard, for the lowest rates.
    TwoHalf,
}

/// The layers of MPEG sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layer {
    One,
    Two,
    Three,
}

impl Version {
    /// The version a header names by `code`.
    const fn of(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::TwoHalf),
            2 => Some(Self::Two),
            3 => Some(Self::One),
            _ => None,
        }
    }

    /// The sample rate a header names by `code`.
    fn rate(self, code: u32) -> Option<NonZeroU32> {
        let of_one = *[44_100, 48_000, 32_000].get(code as usize)?;
        NonZeroU32::new(match self {
            Self::One => of_one,
            Self::Two => of_one / 2,
            Self::TwoHalf => of_one / 4,
        })
    }
}

impl Layer {
    /// The layer a header names by `code`.
    const fn of(code: u32) -> Option<Self> {
        match code {
            1 => Some(Self::Three),
            2 => Some(Self::Two),
            3 => Some(Self::One),
            _ => None,
        }
    }
}

/// What stays the same in every frame of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Kind {
    version: Version,
    layer: Layer,
    rate: NonZeroU32,
    is_mono: bool,
}

/// What the header of a frame says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FrameHead {
    kind: Kind,
    /// With its header; none for a free bitrate, whose frames do not say it.
    len: Option<Bytes<u32>>,
    /// Whether a checksum follows the header.
    has_checksum: bool,
}

impl Kind {
    const fn samples(self) -> Count<Sample, u32> {
        Count::new(match (self.version, self.layer) {
            (_, Layer::One) => 384,
            (Version::One, _) | (_, Layer::Two) => 1152,
            (_, Layer::Three) => 576,
        })
    }

    /// How long a frame of `kbits` kbit/s is, with its header and with `padding`, 1 for one that is a unit longer.
    fn frame_len(self, kbits: u32, padding: u32) -> Bytes<u32> {
        match self.layer {
            Layer::One => Bytes::new((12_000 * kbits / self.rate + padding) * 4),
            Layer::Two | Layer::Three => {
                // 1 kbit/s is 125 bytes a second
                let len = self.samples() * (125 * kbits) / u32::from(self.rate);
                Bytes::new(len.get()) + Bytes::new(padding)
            }
        }
    }

    /// Bytes between the header of a frame of layer III and its sound.
    const fn side_len(self) -> usize {
        match (self.version, self.is_mono) {
            (Version::One, false) => 32,
            (Version::One, true) | (_, false) => 17,
            (_, true) => 9,
        }
    }
}

/// The header of a frame in `bytes`; none where they are not one.
fn frame_head(bytes: [u8; 4]) -> Option<FrameHead> {
    let word = u32::from_be_bytes(bytes);
    if word >> 21 != 0x7ff {
        return None;
    }
    let version = Version::of((word >> 19) & 3)?;
    let layer = Layer::of((word >> 17) & 3)?;
    let rate = version.rate((word >> 10) & 3)?;
    let kind = Kind { version, layer, rate, is_mono: (word >> 6) & 3 == 3 };
    let kbits = bitrate(kind, (word >> 12) & 15)?;
    let len = (kbits > 0).then(|| kind.frame_len(kbits, (word >> 9) & 1));
    Some(FrameHead { kind, len, has_checksum: (word >> 16) & 1 == 0 })
}

/// The bitrate, in kbit/s, of a frame of `kind` that names it by `code`: 0 for a free one, none for the code of none.
fn bitrate(kind: Kind, code: u32) -> Option<u32> {
    const ONE_ONE: [u32; 15] = [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448];
    const ONE_TWO: [u32; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384];
    const ONE_THREE: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
    const TWO_ONE: [u32; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256];
    const TWO_OTHER: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let table = match (kind.version, kind.layer) {
        (Version::One, Layer::One) => ONE_ONE,
        (Version::One, Layer::Two) => ONE_TWO,
        (Version::One, Layer::Three) => ONE_THREE,
        (_, Layer::One) => TWO_ONE,
        (_, Layer::Two | Layer::Three) => TWO_OTHER,
    };
    table.get(code as usize).copied()
}

/// The first frame in `bytes` that another of its kind follows, or that the file ends with, where `bytes` end as the file
/// does (`is_end`); of `kind` where that is known. Its place and header.
fn find(bytes: &[u8], kind: Option<Kind>, is_end: bool) -> Option<(usize, FrameHead)> {
    (0..bytes.len().min(SEARCH_MAX.get() as usize)).find_map(|at| {
        // most bytes begin no frame
        if bytes.get(at) != Some(&0xff) {
            return None;
        }
        let head = frame_head(field(bytes, at)?)?;
        if kind.is_some_and(|kind| kind != head.kind) {
            return None;
        }
        let next = at.checked_add(head.len?.get() as usize)?;
        let is_followed = match field(bytes, next) {
            Some(after) => frame_head(after).is_some_and(|after| after.kind == head.kind) || is_tail(bytes, next),
            None => is_end && next == bytes.len(),
        };
        is_followed.then_some((at, head))
    })
}

/// Whether a tag of the end of a file stands at `at` of `bytes`.
fn is_tail(bytes: &[u8], at: usize) -> bool {
    bytes.get(at..).is_some_and(|rest| TAILS.iter().any(|tail| rest.starts_with(tail)))
}

/// The frames of a file.
#[derive(Debug)]
pub(crate) struct Frames {
    kind: Kind,
    /// Where the first one stands.
    from: Bytes<u64>,
    /// Where the next one stands.
    at: Bytes<u64>,
    /// Its first sample.
    first: Index<Sample, u64>,
    /// The bytes of the last one, by which a gap is measured.
    len: Bytes<u32>,
    /// Whether a frame is looked for: the one that should stand at `at` does not.
    is_lost: bool,
}

impl PacketSource for Frames {
    // were every frame as long as the last one read
    fn about(&self, len: Bytes<u64>) -> Option<Count<Sample, u64>> {
        let frames = len.get().saturating_sub(self.from.get()) / u64::from(self.len.get().max(1));
        Some(Count::new(frames.saturating_mul(u64::from(self.kind.samples().get()))))
    }

    fn rewind(&mut self) {
        self.at = self.from;
        self.first = Index::new(0);
        self.is_lost = false;
    }

    fn next(&mut self, input: &mut Input, damage: &mut Damage, bytes: &mut Vec<u8>) -> io::Result<Next> {
        input.read(self.at, FRAME_MAX, bytes)?;
        if bytes.is_empty() || is_tail(bytes, 0) {
            return Ok(Next::End);
        }
        if let Some(tag) = id3::tag_len(bytes) {
            self.at = Bytes::new(self.at.get().saturating_add(tag.get()));
            return Ok(Next::Passed);
        }
        let head = field(bytes, 0).and_then(frame_head).filter(|head| head.kind == self.kind);
        let Some(len) = head.and_then(|head| head.len).filter(|_| !self.is_lost) else {
            return self.search(input, damage, bytes);
        };
        if bytes.len() < len.get() as usize {
            damage.is_cut = true;
            return Ok(Next::End);
        }
        bytes.truncate(len.get() as usize);
        let place = Place { first: self.first, samples: self.kind.samples() };
        self.pass(len, Count::new(1));
        self.len = len;
        Ok(Next::Packet(place))
    }
}

impl Frames {
    /// Looks for a frame from here on, in at most [SEARCH_MAX]. What is passed stands for the frames of its length,
    /// so the sound after it keeps its time.
    fn search(&mut self, input: &mut Input, damage: &mut Damage, bytes: &mut Vec<u8>) -> io::Result<Next> {
        input.read(self.at, SEARCH_MAX + FRAME_MAX, bytes)?;
        let is_end = bytes.len() < (SEARCH_MAX + FRAME_MAX).get() as usize;
        let found = find(bytes, Some(self.kind), is_end);
        if found.is_none() && is_end {
            // some writers fill the end with zeros
            if bytes.iter().any(|byte| *byte != 0) {
                damage.skip(bytes.len() as u64);
            }
            return Ok(Next::End);
        }
        let passed = found.map_or(SEARCH_MAX.get(), |(at, _)| at as u32);
        if !self.is_lost && passed > 0 {
            damage.lose();
        }
        damage.skip(u64::from(passed));
        let frame = self.len.get().max(1);
        self.pass(Bytes::new(passed), Count::new((passed + frame / 2) / frame));
        self.is_lost = found.is_none();
        Ok(Next::Passed)
    }

    /// Goes on by `bytes`, which stand for `frames`.
    fn pass(&mut self, bytes: Bytes<u32>, frames: Count<Item, u32>) {
        self.at = Bytes::new(self.at.get().saturating_add(u64::from(bytes.get())));
        let samples = u64::from(frames.get()).saturating_mul(u64::from(self.kind.samples().get()));
        self.first = Index::new(self.first.get().saturating_add(samples));
    }
}

/// What the first frame says of the whole file, where it holds that instead of sound.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Info {
    frames: Option<Count<Item, u32>>,
    /// Samples the encoder put before the sound, and after it.
    added: Option<(Count<Sample, u16>, Count<Sample, u16>)>,
}

/// What `frame`, of `head`, says of the whole file: none for a frame of sound.
fn info(frame: &[u8], head: FrameHead) -> Option<Info> {
    if frame.get(36..40) == Some(b"VBRI") {
        return Some(Info { frames: be32(frame, 50).map(Count::new), added: None });
    }
    let from = 4 + head.kind.side_len() + if head.has_checksum { 2 } else { 0 };
    let tag = frame.get(from..)?;
    if !tag.starts_with(b"Xing") && !tag.starts_with(b"Info") {
        return None;
    }
    let flags = be32(tag, 4)?;
    let frames = (flags & 1 != 0).then(|| be32(tag, 8).map(Count::new)).flatten();
    // each flag says that a field is there: frames, bytes, the table to seek by, the quality
    let fields = [4, 4, 100, 4].iter().enumerate().filter(|(bit, _)| flags & (1 << bit) != 0);
    let encoder = tag.get(8 + fields.map(|(_, len)| len).sum::<usize>()..).unwrap_or_default();
    Some(Info { frames, added: added(encoder) })
}

/// The samples before and after the sound that `encoder`, where the encoder tells of itself, says it put there.
fn added(encoder: &[u8]) -> Option<(Count<Sample, u16>, Count<Sample, u16>)> {
    let is_named = encoder.get(..4)?.iter().all(u8::is_ascii_alphanumeric);
    if !is_named || encoder.len() < 24 {
        return None;
    }
    Some((Count::new(be16(encoder, 21)? >> 4), Count::new(be16(encoder, 22)? & 0xfff)))
}

/// What `info` says is the file's own sound, and what became of the rest.
fn kept(info: Info, kind: Kind) -> (Kept, Ends) {
    let frames = info.frames.filter(|frames| frames.get() > 0);
    let total = frames.map(|frames| Count::new(u64::from(frames.get()) * u64::from(kind.samples().get())));
    let (Some(total), Some((before, after))) = (total, info.added) else {
        return (Kept { skipped: Count::new(0), samples: total }, Ends::Unknown);
    };
    let (before, after) = (Count::new(u64::from(before.get())), Count::new(u64::from(after.get())));
    let skipped = (before + DECODER_DELAY).min(total);
    let own = total.saturating_sub(before + after);
    let samples = own.min(total - skipped);
    (Kept { skipped, samples: Some(samples) }, Ends::Cut)
}

/// Opens the MP3 sound in `input`. At most [SEARCH_MAX] after its tags are searched for the first frame, so the
/// length of a file that does not say it stays unknown.
pub(crate) fn open(input: &mut Input) -> Result<Opened, SoundFileError> {
    let mut tags = Tags::default();
    let start = id3::read(input, &mut tags)?;
    let mut bytes = Vec::new();
    input.read(start, SEARCH_MAX + FRAME_MAX, &mut bytes)?;
    let is_end = bytes.len() < (SEARCH_MAX + FRAME_MAX).get() as usize;
    let Some((at, head)) = find(&bytes, None, is_end) else {
        let is_free = field(&bytes, 0).and_then(frame_head).is_some_and(|head| head.len.is_none());
        return Err(if is_free {
            SoundFileError::codec(CONTAINER, "sound of a free bitrate")
        } else {
            SoundFileError::header(CONTAINER, "it has no frame of sound near its start")
        });
    };
    match head.kind.layer {
        Layer::One => return Err(SoundFileError::codec(CONTAINER, "MPEG layer I")),
        Layer::Two => return Err(SoundFileError::codec(CONTAINER, "MPEG layer II")),
        Layer::Three => {}
    }
    let len = head.len.unwrap_or(Bytes::new(0));
    let said = info(bytes.get(at..at + len.get() as usize).unwrap_or_default(), head);
    let (kept, ends) = kept(said.unwrap_or_default(), head.kind);
    let info_len = if said.is_some() { len.get() } else { 0 };
    let from = Bytes::new(start.get().saturating_add(at as u64 + u64::from(info_len)));
    let channels = if head.kind.is_mono {
        NonZeroU16::MIN
    } else {
        NonZeroU16::MIN.saturating_add(1)
    };
    let shape = SoundShape { rate: head.kind.rate, channels };
    let frames = Frames {
        kind: head.kind,
        from,
        at: from,
        first: Index::new(0),
        len,
        is_lost: false,
    };
    let coded = Coded::new(Box::new(frames), decoder(Codec::Mp3, &[])?, shape, kept);
    let head = Head {
        container: "mp3",
        codec: "mp3",
        bits: None,
        encoding: Encoding::Float32,
        shape,
        samples: kept.samples,
        ends,
        tags: tags.into_list(),
    };
    let mut damage = Damage::default();
    if bytes.iter().take(at).any(|byte| *byte != 0) {
        damage.skip(at as u64);
    }
    Ok(Opened { head, body: coded.into(), damage })
}

/// Whether `bytes` begin a frame.
pub(crate) fn is_frame(bytes: &[u8]) -> bool {
    field(bytes, 0).and_then(frame_head).is_some()
}

/// Where the first frame in `bytes` stands that another of its kind follows, or the end of the file (`is_end`).
pub(crate) fn first_frame(bytes: &[u8], is_end: bool) -> Option<usize> {
    find(bytes, None, is_end).map(|(at, _)| at)
}

#[cfg(test)]
#[expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]
mod tests {
    use super::{Info, Kept, Layer, Version, find, frame_head, info, kept};
    use crate::head::Ends;
    use exact_units::{Bytes, Count};

    /// The header of a frame of 128 kbit/s at 44.1 kHz, both channels: 417 bytes.
    const HEAD: [u8; 4] = [0xff, 0xfb, 0x90, 0x64];

    #[test]
    fn a_header_says_the_frame() {
        let head = frame_head(HEAD).expect("a header");
        assert_eq!((head.kind.rate.get(), head.kind.is_mono, head.kind.samples()), (44_100, false, Count::new(1152)));
        assert_eq!(head.len, Some(Bytes::new(417)));
        let low = frame_head([0xff, 0xe3, 0x18, 0xc4]).expect("a header");
        assert_eq!((low.kind.version, low.kind.layer), (Version::TwoHalf, Layer::Three));
        assert_eq!((low.kind.rate.get(), low.kind.samples(), low.len), (8000, Count::new(576), Some(Bytes::new(72))));
        for none in [
            [0xff, 0xfb, 0xf0, 0x64],
            [0xff, 0xfb, 0x9c, 0x64],
            [0xff, 0xeb, 0x90, 0x64],
            [0xff, 0xf9, 0x90, 0x64],
        ] {
            assert_eq!(frame_head(none), None, "{none:02x?}");
        }
    }

    #[test]
    fn a_frame_is_one_that_another_follows() {
        let mut bytes = vec![0; 3 + 417 * 2];
        bytes[3..7].copy_from_slice(&HEAD);
        assert_eq!(find(&bytes, None, false), None, "nothing follows");
        bytes[3 + 417..7 + 417].copy_from_slice(&HEAD);
        assert_eq!(find(&bytes, None, false).map(|(at, _)| at), Some(3));
        bytes[3] = 0;
        assert_eq!(find(&bytes, None, false), None, "the last one could go on");
        assert_eq!(find(&bytes, None, true).map(|(at, _)| at), Some(3 + 417), "the file ends with it");
    }

    #[test]
    fn what_the_encoder_added_is_known_only_where_it_says_so() {
        let head = frame_head(HEAD).expect("a header");
        let mut frame = vec![0; 417];
        assert_eq!(info(&frame, head), None);
        frame[36..44].copy_from_slice(b"Info\0\0\0\x01");
        frame[44..48].copy_from_slice(&11u32.to_be_bytes());
        let bare = info(&frame, head).expect("a frame of information");
        assert_eq!(kept(bare, head.kind).1, Ends::Unknown);
        frame[48..52].copy_from_slice(b"LAME");
        frame[69..72].copy_from_slice(&[0x24, 0x04, 0x2f]);
        let full = info(&frame, head).expect("a frame of information");
        assert_eq!(full.added, Some((Count::new(576), Count::new(1071))));
        let own = Kept { skipped: Count::new(1105), samples: Some(Count::new(11_025)) };
        assert_eq!(kept(full, head.kind), (own, Ends::Cut));
        let lying = Info {
            frames: Some(Count::new(1)),
            added: Some((Count::new(4095), Count::new(4095))),
        };
        assert_eq!(kept(lying, head.kind).0.samples, Some(Count::new(0)));
    }
}
