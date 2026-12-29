//! What `SoundFile` gives of a file by itself: what the reader is held to.

use std::io::Cursor;
use std::path::Path;

use sw_sound_files::{Encoding, SampleValue, SoundFile};

/// What a file gives.
#[derive(Debug)]
pub struct Direct {
    /// Every value in the type the track stores.
    pub values: Vec<f64>,
    /// The first sample of each hole, and how many it has.
    pub gaps: Vec<(u64, u64)>,
}

/// Opens the file `bytes`, called `name`.
pub fn open(name: &str, bytes: &[u8]) -> SoundFile {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    SoundFile::open(Box::new(Cursor::new(bytes.to_vec())), extension).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// All of `file`, in the type its track stores.
pub fn read(file: &mut SoundFile) -> Direct {
    match file.head().encoding {
        Encoding::Int8 | Encoding::Int16 => read_as::<i16>(file),
        Encoding::Int24 | Encoding::Int32 => read_as::<i32>(file),
        Encoding::Float32 | Encoding::Float64 => read_as::<f32>(file),
    }
}

fn read_as<T: SampleValue + Copy + Into<f64>>(file: &mut SoundFile) -> Direct {
    let channels = u64::from(file.head().shape.channels.get());
    let (mut values, mut gaps, mut block) = (Vec::new(), Vec::new(), Vec::<T>::new());
    let mut end = 0;
    while let Some(first) = file.next_block(&mut block).expect("memory reads") {
        let first = first.get();
        assert!(first >= end, "a block goes back");
        if first > end {
            add_gap(&mut gaps, (end, first - end));
        }
        end = first + block.len() as u64 / channels;
        values.extend(block.iter().map(|value| (*value).into()));
    }
    let damage = file.damage();
    if let Some(stated) = file.head().samples.filter(|stated| !damage.is_cut && stated.get() > end) {
        add_gap(&mut gaps, (end, stated.get() - end));
    }
    Direct { values, gaps }
}

/// Adds a gap from sample `at` of `len` samples to `gaps`: one that follows another at once is the same.
pub fn add_gap(gaps: &mut Vec<(u64, u64)>, (at, len): (u64, u64)) {
    match gaps.last_mut() {
        Some((last, held)) if *last + *held == at => *held += len,
        _ => gaps.push((at, len)),
    }
}

/// The bytes of the file `name` that `write` writes.
pub fn written(name: &str, write: impl FnOnce(&Path) -> std::io::Result<()>) -> Vec<u8> {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join(name);
    write(&path).expect("written");
    std::fs::read(&path).expect("read")
}
