//! Ogg sound files opened through the gate (FILE-2): Opus and Vorbis by their extensions, a damaged one with what is
//! missing in its job's phase, and what is refused.

use crate::Bench;
use crate::import::samples_of;
use crate::session::refused;
use crate::sound::path;
use sw_api::Scopewright as _;
use sw_items::sound::SampleFormat;
use sw_session_api::{FileOpened, JOB_PHASE_MAX, Jobs as _, OpenedFile, READ_BUT, Session as _, SessionError, Spill, Tapes as _};
use sw_sound_testkit::ogg;

/// `bytes` as the file `name` in the bench's scratch folder; its path.
pub(crate) fn file(bench: &Bench, name: &str, bytes: &[u8]) -> String {
    let file = bench.root.path().join(name);
    std::fs::write(&file, bytes).expect("written");
    file.to_str().expect("a scratch path is text").to_owned()
}

/// Opens `file` from now, as a sound read at once.
pub(crate) async fn opened(bench: &Bench, file: &str) -> OpenedFile {
    let reply = bench.served.session().tapes().open_file(&Bench::person(), path(file), None, Spill::Ask).await;
    let FileOpened::Sound(opened) = reply.expect("opened") else {
        panic!("a sound, read at once")
    };
    opened
}

/// The phase the job of `opened` ended in.
pub(crate) async fn phase(bench: &Bench, opened: OpenedFile) -> String {
    let info = bench.served.session().jobs().one(&Bench::person(), opened.job).await.expect("the job is listed");
    info.phase.as_str().to_owned()
}

#[tokio::test(start_paused = true)]
async fn an_opus_and_a_vorbis_file_open_with_every_sample() {
    let bench = Bench::new();
    let clips = [
        ("note.opus", ogg::MONO_OPUS, ogg::OPUS_SAMPLES.get(), (48_000, "opus")),
        ("note.OGG", ogg::LONG_OPUS, ogg::LONG_OPUS_SAMPLES.get(), (48_000, "opus")),
        ("note.oga", ogg::MONO_VORBIS, ogg::VORBIS_SAMPLES.get(), (44_100, "vorbis")),
    ];
    for (name, bytes, samples, (rate, codec)) in clips {
        let opened = opened(&bench, &file(&bench, name, bytes)).await;
        assert_eq!(opened.bytes.get(), u64::from(samples) * 4, "{name}: floats of four bytes");
        let at = bench.read(opened).await;
        assert_eq!(phase(&bench, opened).await, "reading", "{name}: nothing is missing");
        assert_eq!(samples_of(&bench, at.run).len(), usize::try_from(samples).expect("small"), "{name}");

        let described = bench.commands.captures().store().described(at.run).expect("the run is described");
        let said = sw_sound::source_of(described.run.as_ref().expect("the run's record")).expect("the file's source");
        assert_eq!((said.rate.get(), said.channels.get()), (rate, 1), "{name}");
        assert_eq!((said.container.as_str(), said.codec.as_str()), ("ogg", codec), "{name}");
        assert_eq!(
            (said.format, said.samples.map(|n| n.get())),
            (SampleFormat::Float32, Some(u64::from(samples))),
            "{name}"
        );
    }
}

/// A file cut short opens with its good part, and its job's phase says that its end may be missing.
#[tokio::test(start_paused = true)]
async fn a_cut_ogg_file_opens_with_its_good_part_and_says_so() {
    let bench = Bench::new();
    let last = *ogg::pages(ogg::LONG_VORBIS).last().expect("pages");
    let cut = file(&bench, "cut.ogg", ogg::LONG_VORBIS.get(..last).expect("within the file"));
    let opened = opened(&bench, &cut).await;
    let at = bench.read(opened).await;
    assert_eq!(samples_of(&bench, at.run).len(), 23_040, "to its last whole page");
    let phase = phase(&bench, opened).await;
    assert_eq!(phase, format!("{READ_BUT}its end may be missing"));
    assert!(phase.len() <= JOB_PHASE_MAX);
}

#[tokio::test(start_paused = true)]
async fn an_ogg_file_of_another_codec_is_refused_and_leaves_no_tape() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    for (name, bytes) in [
        ("flac.ogg", ogg::FLAC),
        ("notes.opus", b"no sound in here".as_slice()),
        ("empty.ogg", b"".as_slice()),
    ] {
        let file = file(&bench, name, bytes);
        let reply = session.tapes().open_file(&cx, path(&file), None, Spill::Ask).await;
        assert_eq!(refused(reply), Some(SessionError::NotSound), "{name}");
    }
    assert!(session.tapes().list(&cx).await.expect("the tapes").is_empty(), "no tape left behind");
}
