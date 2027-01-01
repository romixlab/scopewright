//! `session.analyses.offers` (AI-1, TL-10): what it offers for a track is `sw_jobs::offers::of` of the session's own
//! spectrograms, bursts, presets, rates and running jobs — the same a lane's menu would show.

use crate::Bench;
use std::num::NonZeroU16;
use sw_analyses_api::{Analyses as _, AnalysesByKind, SpectrogramSettings};
use sw_api::Scopewright as _;
use sw_api_types::{TrackId, TrackRef};
use sw_capture::eventfull_store::BankOptions;
use sw_capture::{Tick, Ticks, TrackHints};
use sw_capture_api::{Capture as _, CaptureState};
use sw_script_api::{ScriptUse, Scripts as _};
use sw_session_api::{FilePathOwned, JobStateOwned, Jobs as _, PROJECT_PATH_MAX, Session as _, Tapes as _};
use sw_sound_testkit::Clip;
use sw_track_defs::{BankSignalShape, BankTrack};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_tape::bank::SignalLevels;

/// Samples of the clip: 50 ms at 192 kHz.
const SAMPLES: u32 = 9600;

/// A sound file of a sawtooth opened as a run of the bench's session; its sound track.
async fn sound(bench: &Bench) -> TrackRef {
    sound_of(bench, "ice.wav", 1).await
}

/// A sound file `name` of `channels` sawtooths, interleaved, opened as a run of the bench's session; its sound track.
async fn sound_of(bench: &Bench, name: &str, channels: u16) -> TrackRef {
    let session = bench.served.session();
    let file = bench.root.path().join(name);
    let len = usize::try_from(SAMPLES).expect("a few") * usize::from(channels);
    let samples: Vec<i64> = sw_sound_testkit::saw(16).take(len).collect();
    Clip { rate: 192_000, bytes: 2 }.wav_channels(&file, channels, &samples).expect("the clip written");
    let file = FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(file.to_str().expect("text").to_owned()).expect("short"));
    let opened = session.tapes().open_sound(&Bench::person(), file, None, false).await.expect("opened");
    let run = bench.read(opened).await.run;
    let described = bench.commands.captures().store().described(run).expect("described");
    let def = described.tracks.values().find(|def| def.label == sw_sound::LABEL).expect("a sound track");
    TrackRef {
        run,
        track: sw_capture::eventfull_store::describe::track_def_id(def),
    }
}

/// The analyses of the caller's session, apart by kind, as `session.analyses.list` answers them.
pub(crate) async fn analysed(session: &impl sw_session_api::Session, cx: &CallContext) -> AnalysesByKind {
    AnalysesByKind::of(session.analyses().list(cx).await.expect("the analyses").into_inner())
}

/// What the session's spectrograms, bursts, their presets, the rates, the filters, the heat maps, the operators and the running
/// jobs are, read the way a lane's menu reads them.
pub(crate) async fn known(bench: &Bench, cx: &CallContext) -> sw_jobs::Known {
    let session = bench.served.session();
    let AnalysesByKind {
        spectrograms,
        bursts,
        rates,
        filters,
        heat_maps,
        packets,
        burst_groups,
        operators,
        scripted,
        programmed,
    } = analysed(&session, cx).await;
    let presets = session.analyses().presets(cx).await.expect("read").into_inner();
    let jobs = session.jobs().list(cx).await.expect("read").into_inner();
    let running = jobs.iter().filter(|job| job.state == JobStateOwned::Running).map(|job| job.id).collect();
    let recording = match bench.served.capture().state(cx).await.expect("read") {
        CaptureState::Recording { at, .. } => Some(at.run),
        _ => None,
    };
    let scripts = bench.served.scripts().list(cx).await.expect("read").into_inner();
    let analysis_scripts = scripts.into_iter().filter(|script| script.used_as == ScriptUse::Analysis).collect();
    sw_jobs::Known {
        spectrograms,
        bursts,
        presets,
        rates,
        filters,
        heat_maps,
        packets,
        burst_groups,
        operators,
        scripted,
        analysis_scripts,
        programmed,
        programs: bench.commands.track_programs(),
        running,
        recording,
    }
}

/// `track`'s entries as `sw_jobs::offers::of` gives them over `bench`'s store and session, read the same way a
/// lane's menu reads them.
async fn menu(bench: &Bench, cx: &CallContext, track: TrackId) -> Vec<sw_jobs::Offer> {
    let known = known(bench, cx).await;
    let captures = bench.commands.captures();
    sw_jobs::offers::of(&captures, track, (&known, None))
}

/// Asserts that `session.analyses.offers(track)` carries exactly the entries `sw_jobs::offers::of` gives, which is what
/// a lane's menu shows too.
pub(crate) async fn assert_matches_the_menu(bench: &Bench, cx: &CallContext, track: TrackId) {
    let want = menu(bench, cx, track).await;
    let got = bench.served.session().analyses().offers(cx, track).await.expect("read");
    assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}");
    for (got, want) in got.iter().zip(want.iter()) {
        assert_eq!(got.id.as_str(), want.id, "id");
        assert_eq!(got.label.as_str(), want.label, "{}: label", want.id);
        assert_eq!(got.hover.as_str(), want.hover, "{}: hover", want.id);
        assert_eq!(got.off.as_ref().map(|off| off.as_str()), want.off.as_deref(), "{}: off", want.id);
        let menu: Vec<&str> = got.menu.iter().map(|m| m.as_str()).collect();
        assert_eq!(menu, want.menu, "{}: menu", want.id);
        assert_eq!(got.checked, want.checked, "{}: checked", want.id);
    }
}

#[tokio::test(start_paused = true)]
async fn a_sound_tracks_analyses_are_the_lanes_menu() {
    let bench = Bench::new();
    let cx = Bench::person();
    let input = sound(&bench).await;

    assert_matches_the_menu(&bench, &cx, input.track).await;
    let before = bench.served.session().analyses().offers(&cx, input.track).await.expect("read");
    let spectrogram = before.iter().find(|o| o.id.as_str() == sw_jobs::spectrogram::SPECTROGRAM).expect("offered");
    assert_eq!(spectrogram.off, None, "no spectrogram yet: it can be chosen");

    let job = bench
        .served
        .session()
        .analyses()
        .start(&cx, input, None, SpectrogramSettings::DEFAULT.into())
        .await
        .expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let output = analysed(&bench.served.session(), &cx).await.spectrograms.first().copied().expect("one").output;

    assert_matches_the_menu(&bench, &cx, input.track).await;
    let after = bench.served.session().analyses().offers(&cx, input.track).await.expect("read");
    let spectrogram = after.iter().find(|o| o.id.as_str() == sw_jobs::spectrogram::SPECTROGRAM).expect("offered");
    assert_eq!(spectrogram.off, None, "it has one now and takes another beside it: {after:?}");

    assert_matches_the_menu(&bench, &cx, output.track).await;
    let own = bench.served.session().analyses().offers(&cx, output.track).await.expect("read");
    assert!(own.iter().any(|o| o.checked == Some(true)), "a setting that holds, ticked: {own:?}");
    assert!(own.iter().any(|o| o.id.as_str() == "spectrogram.remove"), "Remove: {own:?}");

    let elsewhere = sw_api_types::TrackId(0xdead);
    assert!(
        bench.served.session().analyses().offers(&cx, elsewhere).await.expect("read").is_empty(),
        "no lane, no entries"
    );
}

/// Two sounds have lanes of one label: an entry names its channel by the lane, with the file that tells them apart.
#[tokio::test(start_paused = true)]
async fn xy_with_names_a_channel_as_its_lane_is_named() {
    let bench = Bench::new();
    let cx = Bench::person();
    let ice = sound_of(&bench, "ice.wav", 2).await;
    sound_of(&bench, "tone.wav", 2).await;
    let offers = menu(&bench, &cx, ice.track).await;
    let xy = offers.iter().filter(|o| o.menu.last().map(String::as_str) == Some(sw_jobs::xy::XY_WITH));
    let labels: Vec<&str> = xy.map(|o| o.label.as_str()).collect();
    let right = format!("{} (file=ice.wav) · channel 2", sw_sound::LABEL);
    assert!(labels.contains(&right.as_str()), "{labels:?}");
}

#[tokio::test(start_paused = true)]
async fn a_stereo_sounds_left_channel_offers_xy_with_its_right_and_a_mono_one_says_why_not() {
    let bench = Bench::new();
    let cx = Bench::person();
    let stereo = sound_of(&bench, "stereo.wav", 2).await;
    assert_matches_the_menu(&bench, &cx, stereo.track).await;
    let offers = menu(&bench, &cx, stereo.track).await;
    let xy: Vec<_> = offers.iter().filter(|o| o.menu.last().map(String::as_str) == Some(sw_jobs::xy::XY_WITH)).collect();
    let [right] = xy.as_slice() else {
        panic!("one other channel: {offers:?}")
    };
    assert_eq!(
        (right.label.as_str(), right.off.as_ref()),
        (format!("{} · channel 2", sw_sound::LABEL).as_str(), None)
    );
    let store = bench.commands.captures().store().clone();
    let pair = sw_jobs::xy::pair_of(&store, stereo.track, &right.id).expect("the entry names a pair");
    let channel = |channel| sw_api_types::SeriesChannel { run: stereo.run, track: stereo.track, channel };
    assert_eq!(pair, sw_api_types::TrackPair { x: channel(0), y: channel(1) });
    assert_eq!(sw_jobs::xy::pair_of(&store, stereo.track, "analyse.xy/00000000000000ff/0"), None, "no such track");

    let mono = sound(&bench).await;
    let offers = menu(&bench, &cx, mono.track).await;
    let xy: Vec<_> = offers.iter().filter(|o| o.menu.last().map(String::as_str) == Some(sw_jobs::xy::XY_WITH)).collect();
    let [none] = xy.as_slice() else {
        panic!("one entry that says why: {offers:?}")
    };
    assert!(none.off.is_some(), "off: its run holds one channel: {none:?}");
}

#[tokio::test(start_paused = true)]
async fn a_bank_still_written_is_offered_what_it_cannot_take_with_the_reason() {
    let bench = Bench::new();
    let captures = bench.commands.captures();
    let mut capture = captures.begin(77).expect("a run");
    let wire = BankSignalShape {
        scope: &[],
        name: "cs",
        width: NonZeroU16::MIN,
        levels: SignalLevels::Two,
    };
    let shape = BankTrack {
        label: "logic",
        dimensions: &[],
        signals: &[wire],
        early: Ticks(0),
    };
    let (track, mut bank) = capture.add_bank(&shape, (Tick(0), BankOptions::default()), TrackHints::default()).expect("a bank");
    bank.push_word(0, Tick(0), 1).expect("in order");
    bank.advance(Tick(10)).expect("in order");

    assert_matches_the_menu(&bench, &Bench::person(), track).await;
    let offers = menu(&bench, &Bench::person(), track).await;
    for id in [sw_jobs::offers::TABLE, sw_jobs::offers::HISTOGRAM] {
        let offer = offers.iter().find(|offer| offer.id == id).expect("offered while the bank is written");
        let why = offer.off.as_deref().expect("a table reads events");
        assert!(why.contains("holds digital signals"), "{id}: {why}");
    }
}
