//! What must hold for any bytes, shared by the fuzz target `sound_files` and the tests.

use core::num::{NonZeroU16, NonZeroU32};
use eventfull_sound::SoundShape;
use std::io::Cursor;
use sw_sound_files::{ByteOrder, Number, RawLayout, SampleValue, SoundFile};

/// Most steps a file of a few kilobytes takes: a packet of a table gives one, and the smallest packet has a byte.
const STEPS_MAX: u64 = 1 << 22;

/// Reads `data` as a sound file of each type of sample, and as raw samples: the samples of each channel of the file, none
/// for one that is refused.
///
/// # Panics
///
/// A block goes back, holds a part of a sample, or the file does not end.
pub fn check(data: &[u8]) -> Option<u64> {
    let shape = SoundShape { rate: NonZeroU32::MIN, channels: NonZeroU16::MIN };
    let layout = RawLayout { shape, number: Number::F64, order: ByteOrder::Little };
    let raw = SoundFile::open_raw(Box::new(Cursor::new(data.to_vec())), layout).ok();
    raw.map(|mut file| read::<f32>(&mut file));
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

/// Reads `file` from where it is to its end: the sample after its last one.
fn read<T: SampleValue>(file: &mut SoundFile) -> u64 {
    let channels = usize::from(file.head().shape.channels.get());
    let (mut block, mut end, mut steps) = (Vec::<T>::new(), 0, 0);
    // bytes in memory read, but a block of a damaged WAV or FLAC file may fail
    while let Ok(Some(first)) = file.next_block(&mut block) {
        assert!(first.get() >= end, "a block goes back");
        assert_eq!(block.len() % channels, 0, "part of a sample");
        end = first.get() + (block.len() / channels) as u64;
        steps += 1;
        assert!(steps < STEPS_MAX, "the file does not end");
    }
    end
}
