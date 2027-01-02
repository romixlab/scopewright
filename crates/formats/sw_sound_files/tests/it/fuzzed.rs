//! What must hold for any bytes, shared by the fuzz target `sound_files` and the tests.

use core::num::{NonZeroU16, NonZeroU32};
use eventfull_sound::SoundShape;
use exact_units::Bytes;
use std::io::Cursor;
use sw_sound_files::written::Written;
use sw_sound_files::{ByteOrder, Damage, Number, Opening, RawLayout, SampleValue, SoundFile, SoundFileError, told};
use sw_sound_testkit::asking::{Asking, Giver};
use symphonia_core::io::MediaSource;

/// Most steps a file of a few kilobytes takes: a packet of a table gives one, and the smallest packet has a byte.
const STEPS_MAX: u64 = 1 << 22;

/// Blocks of which a source keeps four: most inputs are longer than that.
const BLOCK_LEN: Bytes<u64> = Bytes::new(500);

/// Reads `data` as a sound file of each type of sample, and as raw samples: the samples of each channel of the file, none
/// for one that is refused.
///
/// # Panics
///
/// A block goes back, holds a part of a sample, or the file does not end; or the file gives something else when its bytes
/// arrive in pieces.
pub fn check(data: &[u8]) -> Option<u64> {
    let shape = SoundShape { rate: NonZeroU32::MIN, channels: NonZeroU16::MIN };
    let layout = RawLayout { shape, number: Number::F64, order: ByteOrder::Little };
    told(data, Bytes::new(data.len() as u64));
    if let Some(at) = core::str::from_utf8(data).ok().and_then(Written::read) {
        at.since_epoch();
    }
    let raw = SoundFile::open_raw(Box::new(Cursor::new(data.to_vec())), layout).ok();
    raw.map(|mut file| read::<f32>(&mut file));
    let (source, giver) = Asking::in_blocks(data, BLOCK_LEN);
    let (_, nobody) = Asking::twice(&[]);
    let whole = given(Box::new(Cursor::new(data.to_vec())), &nobody);
    assert!(given(Box::new(source), &giver) == whole, "other sound in pieces");
    let mut file = SoundFile::open(Box::new(Cursor::new(data.to_vec())), None).ok()?;
    let samples = read::<f32>(&mut file);
    file.rewind().ok()?;
    assert_eq!(read::<i16>(&mut file), samples, "a rewound file gives as much again");
    if let Some(end) = file.head().samples {
        let middle = exact_units::Index::new(end.get() / 2);
        if file.seek(middle) {
            read::<i32>(&mut file);
        }
    }
    Some(samples)
}

/// What the file in `source` gives, served by `giver`: each block's place, values as bits, and the damage known then. None
/// for one that is refused.
fn given(source: Box<dyn MediaSource>, giver: &Giver) -> Option<Vec<(u64, Vec<u32>, Damage)>> {
    let wanted = |error: &SoundFileError| match error {
        SoundFileError::Wanted { at, len } => Some((*at, *len)),
        _ => None,
    };
    let mut opening = Opening::new(source, None).ok()?;
    let mut file = giver.serve(wanted, || opening.step()).ok()?;
    let (mut blocks, mut block) = (Vec::new(), Vec::<f32>::new());
    while let Ok(Some(first)) = giver.serve(wanted, || file.next_block(&mut block)) {
        blocks.push((first.get(), block.iter().map(|value| value.to_bits()).collect(), file.damage()));
        assert!((blocks.len() as u64) < STEPS_MAX, "the file does not end");
    }
    Some(blocks)
}

/// Reads `file` from where it is to its end: the sample after its last one.
fn read<T: SampleValue>(file: &mut SoundFile) -> u64 {
    let channels = usize::from(file.head().shape.channels.get());
    let (mut block, mut end, mut steps) = (Vec::<T>::new(), 0, 0);
    // bytes in memory read
    while let Ok(Some(first)) = file.next_block(&mut block) {
        assert!(first.get() >= end, "a block goes back");
        assert_eq!(block.len() % channels, 0, "part of a sample");
        end = first.get() + (block.len() / channels) as u64;
        steps += 1;
        assert!(steps < STEPS_MAX, "the file does not end");
    }
    end
}
