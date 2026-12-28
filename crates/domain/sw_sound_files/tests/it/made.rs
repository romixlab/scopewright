//! Files put together here: what no encoder at hand writes, and files too long to keep.

use crate::{Read, loudest, open, read, refused, rest};
use core::num::{NonZeroU16, NonZeroU32};
use eventfull_sound::SoundShape;
use exact_units::Index;
use std::io::{self, Cursor, Seek, SeekFrom};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use sw_sound_files::{ByteOrder, Ends, Number, RawLayout, SoundFile};
use sw_sound_testkit::files;
use symphonia_core::io::MediaSource;

/// A file of `len` bytes that begins with `head`, ends with `tail` and has `filling` between; it counts what is read.
struct Long {
    head: Vec<u8>,
    filling: u8,
    tail: Vec<u8>,
    len: u64,
    at: u64,
    read: Arc<AtomicU64>,
}

impl Long {
    fn new(head: Vec<u8>, filling: u8, tail: Vec<u8>, len: u64) -> Self {
        Self { head, filling, tail, len, at: 0, read: Arc::default() }
    }
}

impl io::Read for Long {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let tail_at = self.len - self.tail.len() as u64;
        let left = usize::try_from(self.len.saturating_sub(self.at)).unwrap_or(usize::MAX).min(out.len());
        for (n, byte) in out[..left].iter_mut().enumerate() {
            let at = self.at + n as u64;
            *byte = match self.head.get(usize::try_from(at).unwrap_or(usize::MAX)) {
                Some(byte) => *byte,
                None if at >= tail_at => self.tail[(at - tail_at) as usize],
                None => self.filling,
            };
        }
        self.at += left as u64;
        self.read.fetch_add(left as u64, Ordering::Relaxed);
        Ok(left)
    }
}

impl Seek for Long {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.at = match to {
            SeekFrom::Start(at) => at,
            SeekFrom::End(by) => self.len.checked_add_signed(by).expect("within the file"),
            SeekFrom::Current(by) => self.at.checked_add_signed(by).expect("within the file"),
        };
        Ok(self.at)
    }
}

impl MediaSource for Long {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

/// The head of an RF64 file, `marker` its first letters, of one channel of 16 bits at 192 kHz, with `samples`.
fn rf64_head(marker: &[u8; 4], samples: u64) -> Vec<u8> {
    let len = samples * 2;
    let ds64 = [
        &28u32.to_le_bytes()[..],
        &(len + 72).to_le_bytes(),
        &len.to_le_bytes(),
        &samples.to_le_bytes(),
        &[0; 4],
    ]
    .concat();
    let rate = 192_000u32;
    let format = [
        &16u32.to_le_bytes()[..],
        &[1, 0, 1, 0],
        &rate.to_le_bytes(),
        &(rate * 2).to_le_bytes(),
        &[2, 0, 16, 0],
    ]
    .concat();
    let unknown = [0xff; 4];
    [marker, &unknown[..], b"WAVE", b"ds64", &ds64, b"fmt ", &format, b"data", &unknown].concat()
}

#[test]
fn a_file_past_4_gib_reads_its_length_from_ds64() {
    const SAMPLES: u64 = 3 << 30;
    for marker in [b"RF64", b"BW64"] {
        let head = rf64_head(marker, SAMPLES);
        let len = head.len() as u64 + SAMPLES * 2;
        let source = Long::new(head, 0, vec![0x34, 0x12], len);
        let mut file = SoundFile::open(Box::new(source), Some("wav")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(file.head().samples.map(|n| n.get()), Some(SAMPLES), "more than a length of 32 bits says");
        assert_eq!(file.missing(), None);
        assert!(file.seek(Index::new(SAMPLES - 3)));
        let mut block: Vec<i16> = Vec::new();
        assert_eq!(file.next_block(&mut block).expect("reads"), Some(Index::new(SAMPLES - 3)));
        assert_eq!(block, [0, 0, 0x1234]);
        assert_eq!(file.next_block(&mut block).expect("reads"), None);
    }
}

// opening does not look for the length, and a step in the middle of junk ends though no frame is found
#[test]
fn a_long_mp3_file_is_read_in_small_steps() {
    const LEN: u64 = 4 << 30;
    const STEP_MAX: u64 = 1 << 20;
    let source = Long::new(files::PLAIN_MP3.bytes.to_vec(), 0x55, Vec::new(), LEN);
    let read = Arc::clone(&source.read);
    let mut file = SoundFile::open(Box::new(source), Some("mp3")).unwrap_or_else(|e| panic!("{e}"));
    assert!(read.swap(0, Ordering::Relaxed) < STEP_MAX, "opened");
    let mut block: Vec<f32> = Vec::new();
    for step in 0..20 {
        let first = file.next_block(&mut block).expect("reads");
        assert!(first.is_some(), "the file is not over");
        assert!(read.swap(0, Ordering::Relaxed) < STEP_MAX, "step {step}");
    }
    assert!(block.is_empty(), "only junk is left");
    assert!(file.damage().skipped.get() > 1 << 20, "{:?}", file.damage());
}

/// The bytes of the box `name` of `file` after its head and `skipped` bytes more.
fn inside(file: &[u8], name: [u8; 4], skipped: usize) -> &[u8] {
    let at = file.windows(4).position(|window| window == name).expect("the box");
    let len = u32::from_be_bytes(file[at - 4..at].try_into().expect("4 bytes")) as usize;
    &file[at + 4 + skipped..at - 4 + len]
}

/// The sound of `aac.m4a` in a Core Audio file whose table of packets says what the encoder added, or says nothing.
pub(crate) fn aac_caf(samples: u64, before: u32) -> Vec<u8> {
    let bytes = files::AAC_M4A.bytes;
    let chunk = |name: &[u8; 4], body: &[u8]| [&name[..], &(body.len() as u64).to_be_bytes(), body].concat();
    let numbers = [0u32, 0, 1024, 2, 0].map(u32::to_be_bytes).concat();
    let description = [&44_100f64.to_be_bytes()[..], b"aac ", &numbers].concat();
    let lens = inside(bytes, *b"stsz", 12).as_chunks::<4>().0.iter().map(|len| u32::from_be_bytes(*len));
    let count = lens.len() as u64;
    let lens: Vec<u8> = lens.flat_map(|len| [0x80 | (len >> 7) as u8, len as u8 & 0x7f]).collect();
    let table = [
        &count.to_be_bytes()[..],
        &samples.to_be_bytes(),
        &before.to_be_bytes(),
        &[0; 4],
        &lens,
    ]
    .concat();
    [
        b"caff\0\x01\0\0".to_vec(),
        chunk(b"desc", &description),
        chunk(b"kuki", inside(bytes, *b"esds", 4)),
        chunk(b"pakt", &table),
        // a writer that did not finish: the sound goes on to the end
        [b"data", &[0xff; 8][..], &[0; 4], inside(bytes, *b"mdat", 0)].concat(),
    ]
    .concat()
}

#[test]
fn aac_in_a_core_audio_file_is_the_same_sound() {
    let whole = read(files::AAC_M4A.bytes);
    let caf = read(&aac_caf(11_025, 1024));
    assert_eq!((caf.head.container, caf.head.codec, caf.head.ends), ("caf", "aac", Ends::Cut));
    assert_eq!(caf.head.samples.map(|n| n.get()), Some(11_025));
    assert!(caf.values == whole.values, "other samples");
    let unsaid = read(&aac_caf(0, 0));
    assert_eq!((unsaid.head.ends, unsaid.samples()), (Ends::Unknown, 12 * 1024));
}

/// `aac.m4a` without its edit list, and with the tag of iTunes that says the same where `silence` is one.
fn itunes(silence: Option<&str>) -> Vec<u8> {
    let mut bytes = files::AAC_M4A.bytes.to_vec();
    let find = |bytes: &[u8], name: &[u8; 4]| bytes.windows(4).position(|window| window == name).expect("the box");
    let edits = find(&bytes, b"edts");
    bytes[edits..edits + 4].copy_from_slice(b"free");
    let Some(silence) = silence else { return bytes };
    let part = |name: &[u8; 4], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes()[..], name, body].concat();
    let tag = part(
        b"----",
        &[
            part(b"mean", b"\0\0\0\0com.apple.iTunes"),
            part(b"name", b"\0\0\0\0iTunSMPB"),
            part(b"data", &[b"\0\0\0\x01\0\0\0\0", silence.as_bytes()].concat()),
        ]
        .concat(),
    );
    // the list of tags is the last thing of the file, so each box around it grows
    for name in [b"moov", b"udta", b"meta", b"ilst"] {
        let at = find(&bytes, name) - 4;
        let len = u32::from_be_bytes(bytes[at..at + 4].try_into().expect("4 bytes")) + tag.len() as u32;
        bytes[at..at + 4].copy_from_slice(&len.to_be_bytes());
    }
    bytes.extend_from_slice(&tag);
    bytes
}

#[test]
fn the_silence_around_aac_is_cut_where_itunes_says_it() {
    let whole = read(files::AAC_M4A.bytes);
    let said = read(&itunes(Some(" 00000000 00000400 000000EF 0000000000002B11 00000000")));
    assert_eq!(said.head.ends, Ends::Cut);
    assert!(said.values == whole.values, "other samples");
    let unsaid = read(&itunes(None));
    assert_eq!((unsaid.head.ends, unsaid.samples()), (Ends::Unknown, 12 * 1024));
    let click = files::AAC_M4A.click.get() as usize;
    assert_eq!(loudest(&unsaid.channel(0)[..5000]), click + 1024, "what is not known is not cut");
}

#[test]
fn raw_samples_are_read_as_the_caller_says() {
    let shape = |channels| SoundShape {
        rate: NonZeroU32::new(8000).expect("not zero"),
        channels: NonZeroU16::new(channels).expect("not zero"),
    };
    let raw = |bytes: &[u8], layout| {
        let mut file = SoundFile::open_raw(Box::new(Cursor::new(bytes.to_vec())), layout).expect("opens");
        let read: Read<i16> = rest(&mut file);
        assert_eq!((read.head.container, read.head.shape), ("raw", layout.shape));
        (read.head.codec, read.head.samples.map(|n| n.get()), read.values)
    };
    // even a file with a header is nothing but samples
    let bytes = b"RIFF\x01\x02\x03";
    let layout = RawLayout { shape: shape(1), number: Number::I16, order: ByteOrder::Little };
    assert_eq!(raw(bytes, layout), ("pcm_s16le", Some(3), vec![0x4952, 0x4646, 0x0201]));
    let layout = RawLayout { shape: shape(2), number: Number::I16, order: ByteOrder::Big };
    assert_eq!(raw(bytes, layout), ("pcm_s16be", Some(1), vec![0x5249, 0x4646]));
    let layout = RawLayout { shape: shape(7), number: Number::U8, order: ByteOrder::Big };
    assert_eq!(raw(bytes, layout).1, Some(1));
    let layout = RawLayout { shape: shape(1025), number: Number::U8, order: ByteOrder::Big };
    let error = SoundFile::open_raw(Box::new(Cursor::new(bytes)), layout).expect_err("too many");
    assert_eq!(error.to_string(), "the header of the raw file is damaged: more than 1024 channels");
}

#[test]
fn a_source_that_fails_once_goes_on_where_it_was() {
    let whole = read(files::ALAC_CAF.bytes);
    let source = Failing { bytes: Cursor::new(files::ALAC_CAF.bytes), reads: 0 };
    let mut file = SoundFile::open(Box::new(source), None).unwrap_or_else(|e| panic!("{e}"));
    let (mut values, mut block, mut errors) = (Vec::<f32>::new(), Vec::new(), 0);
    loop {
        match file.next_block(&mut block) {
            Ok(Some(_)) => values.extend_from_slice(&block),
            Ok(None) => break,
            Err(_) => errors += 1,
        }
    }
    assert!(errors > 0, "no read failed");
    assert!(values == whole.values, "other samples");
}

/// A source of which every seventh read fails once the headers are read.
struct Failing {
    bytes: Cursor<&'static [u8]>,
    reads: u32,
}

impl io::Read for Failing {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.reads += 1;
        if self.reads > 20 && self.reads.is_multiple_of(7) {
            return Err(io::Error::other("the drive is away"));
        }
        self.bytes.read(out)
    }
}

impl Seek for Failing {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.bytes.seek(to)
    }
}

impl MediaSource for Failing {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

#[test]
fn a_header_that_lies_is_an_error_or_a_cut() {
    let mut bytes = files::TONE_AIFF.bytes.to_vec();
    let at = bytes.windows(4).position(|name| name == b"COMM").expect("a format");
    bytes[at + 8..at + 10].copy_from_slice(&0u16.to_be_bytes());
    assert_eq!(refused(&bytes).to_string(), "the header of the AIFF file is damaged: it has no channels");
    let mut bytes = files::TONE_AIFF.bytes.to_vec();
    bytes[at + 10..at + 14].copy_from_slice(&u32::MAX.to_be_bytes());
    let file = open(&bytes, None);
    assert_eq!((file.head().samples.map(|n| n.get()), file.damage().is_cut), (Some(800), true));
    let mut bytes = files::ALAC_CAF.bytes.to_vec();
    let at = bytes.windows(4).position(|name| name == b"pakt").expect("a table");
    bytes[at + 4..at + 12].copy_from_slice(&(1u64 << 40).to_be_bytes());
    assert!(refused(&bytes).to_string().contains("longer than"), "{}", refused(&bytes));
}
