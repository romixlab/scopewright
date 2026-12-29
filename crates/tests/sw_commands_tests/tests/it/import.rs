//! A large sound file read into a session in RAM through the gate (FILE-2): the session asks before a spill, spills
//! first when told, refuses a file past its RAM limit without a disk, and drops a read that was cancelled.

use crate::Bench;
use crate::memory::{MIB, limits, storage};
use crate::project::scratch;
use crate::session::refused;
use crate::sound::path;
use sw_api::Scopewright as _;
use sw_api_types::RunId;
use sw_capture::eventfull_store::describe;
use sw_session_api::{FileOpened, JobStateOwned, Jobs as _, KeptOwned, Session as _, SessionError, Spill, Tapes as _};
use sw_settings::{Bytes, SessionSettings};
use sw_sound::{SoundRead as _, SoundStream as _, TrackSound};
use sw_sound_testkit::Clip;

/// Samples of the clip: 12.5 s at 48 kHz, 1.2 MB as 16-bit samples.
const SAMPLES: usize = 600_000;
/// Bytes the clip's samples take in the store.
const CLIP_BYTES: u64 = 1_200_000;

/// The values of the clip: a sawtooth over 16 bits.
fn values() -> Vec<i64> {
    sw_sound_testkit::saw(16).take(SAMPLES).collect()
}

/// A 16-bit FLAC clip of [values] at 48 kHz in the bench's scratch folder; its path.
fn flac(bench: &Bench) -> String {
    let file = bench.root.path().join("long.flac");
    Clip { rate: 48_000, bytes: 2 }.flac(&file, &values()).expect("the clip written");
    file.to_str().expect("a scratch path is text").to_owned()
}

/// Every sample of the sound track of `run`, at full scale 1.
pub(crate) fn samples_of(bench: &Bench, run: RunId) -> Vec<f32> {
    let store = bench.commands.captures().store().clone();
    let described = store.described(run).expect("the run is described");
    let def = described.tracks.values().find(|def| def.label == sw_sound::LABEL).expect("a sound track");
    let mut sound = TrackSound::open(&bench.commands.captures(), run, describe::track_def_id(def)).expect("the track reads as sound");
    let shape = sound.info().shape();
    let mut stream = sound.sound(sound.span(), shape).expect("a stream");
    let mut out = Vec::new();
    let mut buf = vec![0.0; 8192];
    loop {
        let n = stream.read(&mut buf).expect("a read");
        if n == 0 {
            return out;
        }
        out.extend_from_slice(&buf[..n]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_flac_past_the_setting_asks_then_spills_first_and_reads_back_whole() {
    let bench = Bench::on_files();
    bench.commands.use_session_settings(SessionSettings {
        import_spill_bytes: Bytes::new(MIB),
        ..SessionSettings::default()
    });
    let session = bench.served.session();
    let cx = Bench::person();
    let file = flac(&bench);

    let asked = session.tapes().open_file(&cx, path(&file), None, Spill::Ask).await.expect("answered");
    assert_eq!(asked, FileOpened::SpillAsked { bytes: Bytes::new(CLIP_BYTES) }, "past 1 MiB, it asks");
    assert!(session.jobs().list(&cx).await.expect("the jobs").is_empty(), "nothing read before the answer");
    assert!(session.tapes().list(&cx).await.expect("the tapes").is_empty());

    let FileOpened::Sound(opened) = session.tapes().open_file(&cx, path(&file), None, Spill::First).await.expect("opened") else {
        panic!("a sound read")
    };
    assert_eq!(opened.bytes, Bytes::new(CLIP_BYTES));
    let at = bench.read(opened).await;
    let folders = scratch(&bench);
    assert_eq!(folders.len(), 1, "one scratch folder");
    assert!(
        matches!(storage(&bench).await.kept, KeptOwned::Spilled { .. }),
        "spilled before the samples went in"
    );

    let read = samples_of(&bench, at.run);
    assert_eq!(read.len(), SAMPLES, "every sample");
    for (k, (got, want)) in read.iter().zip(values()).enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "16-bit samples are exact in f32")]
        let want = want as f32 / 32_768.0;
        assert!((got - want).abs() <= f32::EPSILON, "sample {k}: {got} for {want}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_file_read_later_stays_in_ram_unless_it_would_not_fit() {
    let bench = Bench::on_files_within(limits(64 * MIB));
    let session = bench.served.session();
    let cx = Bench::person();
    let file = flac(&bench);
    let FileOpened::Sound(opened) = session.tapes().open_file(&cx, path(&file), None, Spill::Later).await.expect("opened") else {
        panic!("a sound read")
    };
    bench.read(opened).await;
    assert_eq!(storage(&bench).await.kept, KeptOwned::Memory, "below its limits the session stays in RAM");

    let small = Bench::on_files_within(limits(MIB));
    let file = flac(&small);
    let reply = small.served.session().tapes().open_file(&cx, path(&file), None, Spill::Later).await;
    let FileOpened::Sound(opened) = reply.expect("opened") else {
        panic!("a sound read")
    };
    small.read(opened).await;
    let kept = storage(&small).await.kept;
    assert!(
        matches!(kept, KeptOwned::Spilled { .. }),
        "past the RAM limit, a session with a disk spills first: {kept:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_file_past_the_ram_limit_is_refused_before_reading_without_a_disk() {
    let bench = Bench::in_memory_within(limits(MIB));
    let session = bench.served.session();
    let cx = Bench::person();
    let file = flac(&bench);
    let no_room = SessionError::NoRoom { bytes: Bytes::new(CLIP_BYTES), memory_max: Bytes::new(MIB) };
    let reply = session.tapes().open_file(&cx, path(&file), None, Spill::Ask).await;
    assert_eq!(refused(reply), Some(no_room), "no disk to ask about");
    assert_eq!(refused(session.tapes().open_sound(&cx, path(&file), None, false).await), Some(no_room));
    assert!(session.jobs().list(&cx).await.expect("the jobs").is_empty(), "nothing was read");
    assert!(session.tapes().list(&cx).await.expect("the tapes").is_empty());
    let text = no_room.to_string();
    assert!(text.contains("1200000") && text.contains("1048576"), "both sizes: {text}");
    assert!(text.contains("session.memory_max"), "and the setting: {text}");
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_read_drops_its_run() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let file = flac(&bench);
    let opened = session.tapes().open_sound(&cx, path(&file), None, false).await.expect("opened");
    session.jobs().cancel(&cx, opened.job).await.expect("cancelled");
    assert_eq!(bench.ended(opened.job).await, JobStateOwned::Cancelled);
    assert!(session.tapes().list(&cx).await.expect("the tapes").is_empty(), "no tape for the file");
    let state = bench.commands.captures().store().project().state();
    assert!(state.runs.get(&opened.run).is_none_or(|run| run.hidden), "nothing of its run stays");
}
