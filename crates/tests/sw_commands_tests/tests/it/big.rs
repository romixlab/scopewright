//! A large sound file imported into a new session and saved under a name: one project file, nothing beside it (PLAT-8).

use crate::Bench;
use crate::project::at;
use crate::sound::path;
use std::io::{BufWriter, Write as _};
use std::path::Path;
use sw_api::Scopewright as _;
use sw_session_api::{Project as _, Session as _, Tapes as _};

/// Bytes of the samples of the sound file of [a_large_sound_import_saves_as_one_project_file]: 700 MB.
const SOUND_BYTES: u32 = 700_000_000;

/// Samples a second of that file.
const RATE: u32 = 48_000;

/// The most memory the process of [a_large_sound_import_saves_as_one_project_file] may take at its peak: the session
/// holds the samples in RAM once, and the save writes them out piece by piece.
const PEAK_BYTES_MAX: u64 = 2 << 30;

/// Samples written to the file at a time.
const CHUNK_SAMPLES: usize = 1 << 16;

/// Writes a mono 16-bit WAV file of `bytes` bytes of noise at `file`, without holding it in memory.
fn big_wav(file: &Path, bytes: u32) {
    let mut out = BufWriter::new(std::fs::File::create(file).expect("the sound file"));
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&(36 + bytes).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16_u32.to_le_bytes());
    header.extend_from_slice(&1_u16.to_le_bytes());
    header.extend_from_slice(&1_u16.to_le_bytes());
    header.extend_from_slice(&RATE.to_le_bytes());
    header.extend_from_slice(&(RATE * 2).to_le_bytes());
    header.extend_from_slice(&2_u16.to_le_bytes());
    header.extend_from_slice(&16_u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&bytes.to_le_bytes());
    out.write_all(&header).expect("the header");
    // noise from a xorshift, so no chunk of the store compresses
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut chunk = vec![0_u8; CHUNK_SAMPLES * 2];
    let mut left = bytes as usize;
    while left > 0 {
        for byte in &mut chunk {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *byte = state.to_le_bytes()[0];
        }
        let now = left.min(chunk.len());
        out.write_all(&chunk[..now]).expect("samples");
        left -= now;
    }
    out.flush().expect("written");
}

/// The peak resident memory of this process, from `/proc/self/status`.
pub(crate) fn peak_bytes() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("the process status");
    let line = status.lines().find(|line| line.starts_with("VmHWM:")).expect("the peak line");
    let kib: u64 = line.split_whitespace().nth(1).and_then(|kib| kib.parse().ok()).expect("kibibytes");
    kib * 1024
}

/// Heavy: run it alone, with `TMPDIR` on a disk.
#[tokio::test(start_paused = true)]
#[ignore = "heavy: writes, imports and saves a 700 MB sound file"]
async fn a_large_sound_import_saves_as_one_project_file() {
    let bench = Bench::on_files();
    let cx = Bench::person();
    let sound = bench.root.path().join("big.wav");
    big_wav(&sound, SOUND_BYTES);
    let file = sound.to_str().expect("a scratch path is text");
    let opened = bench.served.session().tapes().open_sound(&cx, path(file), None, false).await.expect("opened");
    bench.read(opened).await;

    let projects = bench.root.path().join("projects");
    std::fs::create_dir_all(&projects).expect("the projects folder");
    let project = projects.join("big.wwt");
    bench.served.session().project().save_as(&cx, at(&project)).await.expect("saved");
    assert!(project.is_file(), "one project file");
    let beside: Vec<_> = std::fs::read_dir(&projects)
        .expect("the projects folder")
        .map(|e| e.expect("an entry").file_name())
        .collect();
    assert_eq!(beside, ["big.wwt"], "nothing beside it");
    let size = std::fs::metadata(&project).expect("the file").len();
    assert!(size >= u64::from(SOUND_BYTES), "it holds the samples: {size} bytes");
    let peak = peak_bytes();
    assert!(peak < PEAK_BYTES_MAX, "a peak of {peak} bytes");
}
