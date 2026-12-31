//! Operators ▸ Split channels through the gate (TL-283): a series of several channels, whatever wrote it, gets a track
//! per channel. A track follows a run still recorded, one split before is found again, and a saved project keeps all.

use crate::Bench;
use crate::analyses::analysed;
use crate::files::sound;
use crate::lanes::{done, onto, saw, track_of};
use crate::project::at;
use crate::session::refused;
use std::num::{NonZeroU16, NonZeroU32};
use sw_analyses_api::{Analyses as _, AnalysisKind, Operator, OperatorInfoOwned, ResultLane, SPLIT_CHANNELS_MAX};
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TrackRef};
use sw_capture::eventfull_store::SeriesWriter;
use sw_capture::{Capture, SeriesTrack, Tick, TrackHints};
use sw_session_api::{JobStateOwned, Jobs as _, Project as _, Session as _, SessionError};
use sw_sound_testkit::Clip;
use ww_si::{Magnitude, Nanos};
use ww_tape::Element;

/// Channels of the converter.
pub(crate) const CHANNELS: u16 = 4;

/// A converter's samples of `channels` channels being recorded onto a run of `bench`'s session, none written yet.
pub(crate) fn converter(bench: &Bench, channels: u16) -> (Capture, SeriesWriter, TrackRef) {
    converter_at(bench, channels, (u64::from(channels), Tick(0)))
}

/// [converter] as the run of nonce `nonce`, which begins at `start` of the session.
pub(crate) fn converter_at(bench: &Bench, channels: u16, (nonce, start): (u64, Tick)) -> (Capture, SeriesWriter, TrackRef) {
    let captures = bench.commands.captures();
    // on a clock of its own that stands on the session's, as a device's recording does
    let clock = captures.file_clock(nonce);
    let mut capture = captures.begin_file(nonce, clock, None).expect("a run");
    captures.place_file(clock, start).expect("placed");
    let shape = SeriesTrack {
        label: "adc",
        dimensions: &[],
        channels: NonZeroU16::new(channels).expect("not 0"),
        element: Element::I16,
        rate: NonZeroU32::new(1_000).expect("not 0"),
        scale: Magnitude::ONE,
    };
    let (track, writer) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
    captures.show_open(capture.id(), &[track], (clock, Tick(0))).expect("shown while it records");
    let input = TrackRef { run: capture.id(), track };
    (capture, writer, input)
}

/// Samples `range` of the converter: channel `c` of sample `n` is worth `1000 c + n`.
pub(crate) fn samples(range: std::ops::Range<i16>) -> Vec<i16> {
    range.flat_map(|n| (0..CHANNELS as i16).map(move |c| 1_000 * c + n)).collect()
}

/// The values the track `at` holds now, those not sealed yet included.
fn values(bench: &Bench, at: TrackRef) -> Vec<i16> {
    let held = bench.commands.captures().store().read_run(at.run).expect("the run reads");
    let read = held.chain_of(at.track).samples::<i16>(at.track, None).expect("its samples");
    read.runs.into_iter().flat_map(|run| run.values).collect()
}

/// The session's operators.
async fn operators(bench: &Bench) -> Vec<OperatorInfoOwned> {
    analysed(&bench.served.session(), &Bench::person()).await.operators
}

/// Lets the jobs that follow a recording take another round.
pub(crate) async fn a_round() {
    for _ in 0..40 {
        tokio::task::yield_now().await;
    }
}

/// A stereo sound of `frames` frames at 48 kHz, the right channel the left negated, as file `name`; its path.
fn stereo(bench: &Bench, name: &str, frames: i64) -> String {
    let file = bench.root.path().join(name);
    let values: Vec<i64> = (0..frames).flat_map(|n| [n % 1_000 + 1, -(n % 1_000) - 1]).collect();
    Clip { rate: 48_000, bytes: 2 }.wav_channels(&file, 2, &values).expect("the clip written");
    file.to_str().expect("text").to_owned()
}

#[tokio::test(start_paused = true)]
async fn a_converters_channels_get_a_track_each_that_grows_with_the_recording() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let (capture, mut writer, input) = converter(&bench, CHANNELS);
    writer.push_samples(&samples(0..10)).expect("written");

    let tracks = session.analyses().split(&cx, input).await.expect("split").into_inner();
    assert_eq!(tracks.len(), usize::from(CHANNELS), "a track per channel");
    a_round().await;
    let of = |channel: i16, end: i16| (0..end).map(|n| 1_000 * channel + n).collect::<Vec<i16>>();
    for (channel, track) in (0..).zip(&tracks) {
        assert_eq!(values(&bench, *track), of(channel, 10), "channel {channel} before anything seals");
    }
    let listed = operators(&bench).await;
    let job = listed.first().and_then(|part| part.job).expect("a job");
    assert!(listed.iter().all(|part| part.job == Some(job)), "one job reads them all: {listed:?}");
    let labels: Vec<&str> = listed.iter().filter_map(|part| part.settings.label.as_ref()).map(|label| label.as_str()).collect();
    assert_eq!(labels, ["adc · channel 1", "adc · channel 2", "adc · channel 3", "adc · channel 4"]);

    writer.push_samples(&samples(10..25)).expect("written");
    a_round().await;
    for (channel, track) in (0..).zip(&tracks) {
        assert_eq!(values(&bench, *track), of(channel, 25), "channel {channel} follows");
    }
    let running = session.jobs().one(&cx, job).await.expect("listed").state;
    assert_eq!(running, JobStateOwned::Running, "it goes on as long as the recording");

    writer.push_samples(&samples(25..30)).expect("written");
    drop(writer);
    capture.close().expect("closed");
    a_round().await;
    assert_eq!(session.jobs().one(&cx, job).await.expect("listed").state, JobStateOwned::Done);
    for (channel, track) in (0..).zip(&tracks) {
        assert_eq!(values(&bench, *track), of(channel, 30), "channel {channel} holds the end");
    }
}

#[tokio::test(start_paused = true)]
async fn a_split_made_before_is_found_again_and_a_removed_channel_alone_is_made_anew() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let file = stereo(&bench, "pair.wav", 4_800);
    let input = track_of(&bench, sound(&bench, &file, None).await.run);

    let first = session.analyses().split(&cx, input).await.expect("split").into_inner();
    done(&bench, operators(&bench).await.iter().map(|part| part.job)).await;
    let left = values(&bench, first[0]);
    assert_eq!((left.len(), &left[..3]), (4_800, &[1, 2, 3][..]), "the left channel");
    assert_eq!(values(&bench, first[1]).get(..3), Some(&[-1, -2, -3][..]), "the right channel");

    let before = operators(&bench).await;
    let again = session.analyses().split(&cx, input).await.expect("found").into_inner();
    assert_eq!((again, operators(&bench).await), (first.clone(), before), "nothing is made twice");

    session.analyses().drop(&cx, input, AnalysisKind::Operator, ResultLane(1)).await.expect("dropped");
    let anew = session.analyses().split(&cx, input).await.expect("split").into_inner();
    done(&bench, operators(&bench).await.iter().map(|part| part.job)).await;
    assert_eq!(anew[0], first[0], "the left channel's track stays");
    assert_ne!(anew[1].run, first[1].run, "the right channel's is made again");
    assert_eq!(operators(&bench).await.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_run_placed_later_gets_its_channels_on_the_same_tracks() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let start = |seconds: i64| SessionTime::new(Nanos::new(seconds * 1_000_000_000));
    let file = stereo(&bench, "first.wav", 4_800);
    let input = track_of(&bench, sound(&bench, &file, Some(start(0))).await.run);
    let tracks = session.analyses().split(&cx, input).await.expect("split").into_inner();
    done(&bench, operators(&bench).await.iter().map(|part| part.job)).await;

    let placed = onto(&bench, &stereo(&bench, "second.wav", 2_400), input, start(1)).await;
    let added: Vec<OperatorInfoOwned> = operators(&bench).await.into_iter().filter(|part| part.input.run == placed.run).collect();
    done(&bench, added.iter().map(|part| part.job)).await;
    let mut on: Vec<_> = added.iter().map(|part| (part.settings.operator.clone(), part.output.track)).collect();
    on.sort_by_key(|(operator, _)| matches!(operator, Operator::Channel(channel) if channel.get() == 1));
    assert_eq!(on.iter().map(|(_, track)| *track).collect::<Vec<_>>(), [tracks[0].track, tracks[1].track]);
    assert!(added.iter().all(|part| values(&bench, part.output).len() == 2_400), "{added:?}");
}

#[tokio::test(start_paused = true)]
async fn a_saved_project_opens_with_its_channels() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("pair.wwt");
    let cx = Bench::person();
    let (input, tracks) = {
        let bench = Bench::on_files();
        let clip = stereo(&bench, "pair.wav", 4_800);
        let input = track_of(&bench, sound(&bench, &clip, None).await.run);
        let session = bench.served.session();
        let tracks = session.analyses().split(&cx, input).await.expect("split").into_inner();
        done(&bench, operators(&bench).await.iter().map(|part| part.job)).await;
        session.project().save_as(&cx, at(&file)).await.expect("saved");
        (input, tracks)
    };

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let listed = operators(&bench).await;
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert!(
        listed.iter().all(|part| part.job.is_none() && part.samples.get() == 4_800),
        "read, not made again: {listed:?}"
    );
    let again = session.analyses().split(&cx, input).await.expect("found").into_inner();
    assert_eq!(again, tracks, "found in the opened project");
}

/// A project saved while its split still follows a recording holds a part of each channel's track: opened again, the
/// parts are made whole.
#[tokio::test(start_paused = true)]
async fn a_project_saved_during_a_split_makes_it_whole_when_opened() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("live.wwt");
    let cx = Bench::person();
    let input = {
        let bench = Bench::on_files();
        let (capture, mut writer, input) = converter(&bench, CHANNELS);
        writer.push_samples(&samples(0..10)).expect("written");
        let session = bench.served.session();
        session.analyses().split(&cx, input).await.expect("split");
        a_round().await;
        session.project().save_as(&cx, at(&file)).await.expect("saved");
        writer.push_samples(&samples(10..30)).expect("written");
        drop(writer);
        capture.close().expect("closed");
        assert!(
            operators(&bench).await.iter().all(|part| part.samples.get() < 30),
            "saved before the split read all"
        );
        session.project().close(&cx).await.expect("closed");
        input
    };

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    a_round().await;
    let tracks = session.analyses().split(&cx, input).await.expect("found").into_inner();
    done(&bench, operators(&bench).await.iter().map(|part| part.job)).await;
    assert_eq!(operators(&bench).await.len(), usize::from(CHANNELS), "one result per channel");
    for (channel, track) in (0..).zip(&tracks) {
        let whole: Vec<i16> = (0..30).map(|n| 1_000 * channel + n).collect();
        assert_eq!(values(&bench, *track), whole, "channel {channel}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_track_with_nothing_to_split_is_refused_and_its_menu_says_why() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let mono = track_of(&bench, sound(&bench, &saw(&bench, "mono.wav"), None).await.run);
    assert_eq!(refused(session.analyses().split(&cx, mono).await), Some(SessionError::WrongParams));
    let offers = session.analyses().offers(&cx, mono.track).await.expect("the menu");
    let offer = offers.iter().find(|offer| offer.id.as_str() == sw_jobs::operator::SPLIT).expect("offered");
    assert!(offer.off.as_ref().is_some_and(|why| why.contains("one channel")), "{offer:?}");

    let (_capture, _writer, wide) = converter(&bench, SPLIT_CHANNELS_MAX as u16 + 1);
    assert_eq!(refused(session.analyses().split(&cx, wide).await), Some(SessionError::WrongParams));

    let events = crate::rate::bursts(&bench).await;
    assert_eq!(refused(session.analyses().split(&cx, events).await), Some(SessionError::NotSeries));
}

/// The channels of a recording that came in many blocks are kept in whole chunks, not a chunk for each block (TL-283).
#[tokio::test(start_paused = true)]
async fn a_long_recordings_channels_are_kept_in_whole_chunks() {
    let bench = Bench::new();
    let (capture, mut writer, input) = converter(&bench, CHANNELS);
    let tracks = bench.served.session().analyses().split(&Bench::person(), input).await.expect("split").into_inner();
    let (blocks, block) = (100, 20);
    for n in 0..blocks {
        writer.push_samples(&samples(n * block..(n + 1) * block)).expect("written");
        a_round().await;
    }
    drop(writer);
    capture.close().expect("closed");
    done(&bench, operators(&bench).await.iter().map(|part| part.job)).await;

    for track in tracks {
        let held = bench.commands.captures().store().read_run(track.run).expect("the run reads");
        let read = held.chain_of(track.track).samples::<i16>(track.track, None).expect("its samples");
        assert_eq!(read.runs.iter().map(|run| run.values.len()).sum::<usize>(), 2_000, "every sample of {track:?}");
        assert_eq!(read.chunks_visited, 1, "4 kB of {track:?} fit one chunk");
    }
}
