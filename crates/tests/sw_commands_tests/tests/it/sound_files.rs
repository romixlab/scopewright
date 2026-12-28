//! Sound files of more formats opened through the gate (FILE-22): each with every sample, a film with what is left out,
//! and a codec that is not read.

use crate::Bench;
use crate::import::samples_of;
use crate::ogg::{file, opened, phase};
use crate::session::refused;
use crate::sound::path;
use sw_api::Scopewright as _;
use sw_session_api::{READ_BUT, Session as _, SessionError, Spill, Tapes as _};
use sw_sound_testkit::files;

#[tokio::test(start_paused = true)]
async fn a_file_of_each_format_opens_with_every_sample() {
    let bench = Bench::new();
    for clip in files::ALL {
        let name = clip.name;
        let opened = opened(&bench, &file(&bench, name, clip.bytes)).await;
        let at = bench.read(opened).await;
        let samples = usize::try_from(clip.samples.get()).expect("small") * usize::from(clip.channels);
        assert_eq!(samples_of(&bench, at.run).len(), samples, "{name}");

        let described = bench.commands.captures().store().described(at.run).expect("the run is described");
        let said = sw_sound::source_of(described.run.as_ref().expect("the run's record")).expect("the file's source");
        assert_eq!(said.rate.get(), clip.rate.get(), "{name}");
        assert_eq!(said.channels.get(), u16::from(clip.channels), "{name}");
        assert_eq!((said.container.as_str(), said.codec.as_str()), (clip.container, clip.codec), "{name}");
        assert_eq!(said.samples.map(|n| n.get()), Some(u64::from(clip.samples.get())), "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_film_opens_its_first_sound_and_says_what_is_left_out() {
    let bench = Bench::new();
    let opened = opened(&bench, &file(&bench, "film.mp4", files::FILM_MP4.bytes)).await;
    bench.read(opened).await;
    assert_eq!(phase(&bench, opened).await, format!("{READ_BUT}it holds more sounds and its picture is left out"));
}

/// How long an MP3 file is shows only at its end when its first frame does not say it.
#[tokio::test(start_paused = true)]
async fn an_mp3_file_of_unknown_length_is_read_to_its_end() {
    let bench = Bench::new();
    let opened = opened(&bench, &file(&bench, "plain.MP3", files::PLAIN_MP3.bytes)).await;
    let at = bench.read(opened).await;
    let samples = u32::try_from(samples_of(&bench, at.run).len()).expect("small");
    assert!(samples >= files::PLAIN_MP3.samples.get(), "{samples} samples");
    assert_eq!(phase(&bench, opened).await, format!("{READ_BUT}an encoder's silence may surround it"));
}

#[tokio::test(start_paused = true)]
async fn a_codec_that_is_not_read_is_refused_and_leaves_no_tape() {
    let bench = Bench::new();
    let (session, cx) = (bench.served.session(), Bench::person());
    for (name, bytes) in [
        ("film.mp4", files::AC3_MP4),
        ("parts.m4a", files::FRAGMENTS_MP4),
        ("no.aiff", b"no sound".as_slice()),
    ] {
        let file = file(&bench, name, bytes);
        let reply = session.tapes().open_file(&cx, path(&file), None, Spill::Ask).await;
        assert_eq!(refused(reply), Some(SessionError::NotSound), "{name}");
    }
    assert!(session.tapes().list(&cx).await.expect("the tapes").is_empty(), "no tape left behind");
}
