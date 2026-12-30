//! Sound files taken into a session by the reader in the worker's program, as the app does it (FILE-2, FILE-23).

use crate::PROGRAM;
use futures_lite::future::block_on;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_commands::{Commands, Limits, Served};
use sw_data::import::Importer;
use sw_session_api::{FileOpened, FilePathOwned, JobStateOwned, Jobs as _, Session as _, Spill, Tapes as _};
use sw_session_host::{Clock as _, SystemClock, Threads};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Millis};

/// How often a job is looked at.
const LOOK: Millis<u32> = Millis::new(2);
/// Bytes a [`wav`] is written in at a time.
const BLOCK: usize = 1 << 20;

/// An app whose sessions lie under `root` and whose readers run in the worker's program.
fn app(root: &Path) -> Arc<Served> {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
    let folders = sw_paths::Folders::under(root.to_owned());
    let commands = Commands::on_files(Arc::new(actors), clock, Arc::new(Threads), folders, [7; 16], Limits::default());
    let commands = commands.expect("an untitled project");
    commands.use_importer(Importer::new(PathBuf::from(PROGRAM)));
    Arc::new(commands.served())
}

/// A stereo WAV file of 16-bit samples, `blocks` MiB of them, written a block at a time.
fn wav(path: &Path, blocks: u32) {
    let data = blocks * u32::try_from(BLOCK).expect("small");
    let mut file = std::io::BufWriter::new(std::fs::File::create(path).expect("made"));
    let mut head = b"RIFF".to_vec();
    head.extend_from_slice(&(36 + data).to_le_bytes());
    head.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    head.extend_from_slice(&48_000_u32.to_le_bytes());
    head.extend_from_slice(&192_000_u32.to_le_bytes());
    head.extend_from_slice(b"\x04\0\x10\0data");
    head.extend_from_slice(&data.to_le_bytes());
    file.write_all(&head).expect("written");
    let mut state = 1_u32;
    for _ in 0..blocks {
        let block: Vec<u8> = std::iter::repeat_with(|| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state.to_be_bytes()
        })
        .take(BLOCK / 4)
        .flatten()
        .collect();
        file.write_all(&block).expect("written");
    }
    file.flush().expect("written");
}

/// Takes `file` in to its end; how the job ended.
fn taken(app: &Served, file: &Path) -> JobStateOwned {
    let cx = CallContext::local();
    let path = FilePathOwned(MaxLen::new(file.to_str().expect("text").to_owned()).expect("short"));
    let opened = block_on(app.session().tapes().open_file(&cx, path, None, Spill::First)).expect("opened");
    let FileOpened::Sound(opened) = opened else {
        panic!("a sound: {opened:?}")
    };
    loop {
        let state = block_on(app.session().jobs().one(&cx, opened.job)).expect("listed").state;
        if state != JobStateOwned::Running {
            return state;
        }
        std::thread::sleep(LOOK.into());
    }
}

fn runs(app: &Served) -> usize {
    let tapes = block_on(app.session().tapes().list(&CallContext::local())).expect("the tapes");
    tapes.iter().map(|tape| tape.runs.len()).sum()
}

#[test]
fn a_sound_comes_through_the_program_as_one_step_of_the_history() {
    use sw_session_api::History as _;
    let root = tempfile::tempdir().expect("a folder");
    let app = app(root.path());
    let file = root.path().join("take.wav");
    sw_sound_testkit::Clip { rate: 48_000, bytes: 2 }.wav(&file, &[1_000; 9_600]).expect("written");
    assert_eq!(taken(&app, &file), JobStateOwned::Done);
    assert_eq!(runs(&app), 1);
    let session = app.session();
    let history = session.history();
    block_on(history.undo(&CallContext::local())).expect("undone");
    assert_eq!(runs(&app), 0);
    block_on(history.redo(&CallContext::local())).expect("redone");
    assert_eq!(runs(&app), 1);
}

/// What the system tells of this process's memory: what it holds now, `VmRSS:`, or the most since [`count_anew`], `VmHWM:`.
#[cfg(target_os = "linux")]
fn memory(what: &str) -> Bytes<u64> {
    let status = std::fs::read_to_string("/proc/self/status").expect("the system tells it");
    let line = status.lines().find_map(|line| line.strip_prefix(what)).expect("a line of it");
    let held: u64 = line.trim().trim_end_matches("kB").trim().parse().expect("a number");
    Bytes::new(held * 1024)
}

#[cfg(target_os = "linux")]
fn count_anew() {
    std::fs::write("/proc/self/clear_refs", "5").expect("the system counts anew");
}

/// A file three times as long takes no more memory of the app: its samples go from the program to the disk. Both files are
/// larger than what the store keeps of a run in memory, 64 MiB of its samples. What the process held before counts for neither:
/// the allocator keeps some of the first one's memory for the second.
#[cfg(target_os = "linux")]
#[test]
fn the_memory_of_the_app_does_not_grow_with_the_file() {
    let held = [128, 384].map(|blocks| {
        let root = tempfile::tempdir().expect("a folder");
        let app = app(root.path());
        let file = root.path().join("long.wav");
        wav(&file, blocks);
        count_anew();
        let before = memory("VmRSS:").get();
        assert_eq!(taken(&app, &file), JobStateOwned::Done);
        memory("VmHWM:").get().saturating_sub(before) >> 20
    });
    let [short, long] = held;
    assert!(long < short + 48, "{long} MiB for 384 MiB of sound, {short} MiB for 128 MiB");
}
