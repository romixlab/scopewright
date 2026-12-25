//! A sound file opened into the session draws as a waveform lane; a click on it and Space play it on the sound device
//! through eventfull's player, a second Space pauses it (FILE-2). A fake device and a manual wall clock: what plays
//! follows from the steps the test takes.

use crate::session::TestSession;
use crate::{HELD_AT_NS, PERSON, State, SteppingClock, harness_of, settle};
use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_player::FakeAudioOut;
use eventfull_view::ManualPlayClock;
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use std::time::Duration;
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{FilePathOwned, JobId, JobStateOwned, Jobs as _, PROJECT_PATH_MAX, Session as _, Tapes as _};
use sw_api_types::{SessionTime, TrackId};
use sw_capture::Tick;
use sw_commands::Commands;
use sw_session_host::Clock;
use sw_sound::{SoundShape, TrackSound};
use sw_sound_testkit::Clip;
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The clip's rate: low, so a clip that covers the whole window stays short.
pub(crate) const RATE: u32 = 8_000;
/// The clip's length: from 0 it covers the window around the held session time, wherever follow puts it.
pub(crate) const SECONDS: u32 = 20;
/// The fake device's rate: the player resamples the clip to it.
const DEVICE_RATE: u32 = 48_000;
/// Samples the fake device takes at one callback: a tenth of a second.
const CALLBACK_SAMPLES: usize = 4_800;
/// Against a hang only: the player's reader fills the feed long before.
const WAIT: Duration = Duration::from_secs(60);

/// Samples of a ramp of the clip, over its full scale: about a second at [RATE].
const RAMP_SAMPLES: i64 = 8_192;

/// A session holding a 16-bit clip of [SECONDS] opened at session time 0, and the clip's track: a ramp over full scale
/// that repeats, so its waveform shows its shape.
fn opened(dir: &std::path::Path) -> (TestSession, TrackId) {
    let ramps: Vec<i64> = (0..i64::from(RATE * SECONDS)).map(|k| (k % RAMP_SAMPLES) * 8 - 32_768).collect();
    opened_with(dir, &ramps)
}

/// A session holding a 16-bit clip of `samples` at [RATE] opened at session time 0, and the clip's track.
pub(crate) fn opened_with(dir: &std::path::Path, samples: &[i64]) -> (TestSession, TrackId) {
    opened_at(dir, RATE, samples)
}

/// A session holding a 16-bit clip of `samples` at `rate` opened at session time 0, and the clip's track.
pub(crate) fn opened_at(dir: &std::path::Path, rate: u32, samples: &[i64]) -> (TestSession, TrackId) {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let track = opened_in(&commands, dir, rate, samples);
    (commands, track)
}

/// The person and a clock held at [HELD_AT_NS], as a session of the tests takes them.
pub(crate) fn person_at_held() -> (Arc<Actors>, Arc<dyn Clock>) {
    let clock = Arc::new(SteppingClock::new(HELD_AT_NS));
    let actors = Actors::new(PERSON, Settings::default(), clock.now()).expect("the person joins");
    (Arc::new(actors), clock)
}

/// Opens a 16-bit clip of `samples` at `rate`, written to `dir`, into the session of `commands` at session time 0: its
/// track.
pub(crate) fn opened_in(commands: &Commands, dir: &std::path::Path, rate: u32, samples: &[i64]) -> TrackId {
    let file = dir.join("ice.wav");
    Clip { rate, bytes: 2 }.wav(&file, samples).expect("the clip written");
    read_in(commands, &file)
}

/// Opens a 16-bit clip of `frames`, `channels` samples each interleaved, at `rate`, written to `dir`, into the session
/// of `commands` at session time `start`: its track.
pub(crate) fn opened_channels(
    commands: &Commands,
    dir: &std::path::Path,
    (rate, channels): (u32, u16),
    frames: &[i64],
    start: Nanos<i64>,
) -> TrackId {
    let file = dir.join("stereo.wav");
    Clip { rate, bytes: 2 }.wav_channels(&file, channels, frames).expect("the clip written");
    read_at(commands, &file, start)
}

/// Opens the sound file at `file` into the session of `commands` at session time 0 and waits until it is read: its
/// track.
fn read_in(commands: &Commands, file: &std::path::Path) -> TrackId {
    read_at(commands, file, Nanos::new(0))
}

/// Opens the sound file at `file` into the session of `commands` at session time `start` and waits until it is read:
/// its track.
pub(crate) fn read_at(commands: &Commands, file: &std::path::Path, start: Nanos<i64>) -> TrackId {
    let path = file.to_str().expect("a scratch path is text").to_owned();
    let path = FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(path).expect("a short path"));
    let served = commands.clone().served();
    let session = served.session();
    let opened =
        futures_lite::future::block_on(session.tapes().open_sound(&CallContext::local(), path, Some(SessionTime::new(start)), false))
            .expect("opened");
    read(commands, opened.job);
    let sound = TrackSound::at(&commands.captures(), Tick(start.get() + 1))
        .expect("a read")
        .expect("the clip is there");
    sound.track()
}

/// Waits until the session of `commands` has read the file of job `job`.
pub(crate) fn read(commands: &Commands, job: JobId) {
    read_with(commands, job, std::thread::yield_now);
}

/// [read], calling `turn` between two looks: what lets the session's background work go on.
pub(crate) fn read_with(commands: &Commands, job: JobId, turn: impl Fn()) {
    let served = commands.clone().served();
    let session = served.session();
    let since = std::time::Instant::now();
    loop {
        let info = futures_lite::future::block_on(session.jobs().one(&CallContext::local(), job)).expect("the job is listed");
        match info.state {
            JobStateOwned::Running => assert!(since.elapsed() < WAIT, "the clip is still read"),
            JobStateOwned::Done => return,
            other => panic!("the clip was not read: {other:?}"),
        }
        turn();
    }
}

fn press(h: &mut Harness<'_, State>, at: Pos2, pressed: bool) {
    press_with(h, at, pressed, PointerButton::Primary);
}

/// Presses or lets go `button` at `at`, then a frame.
pub(crate) fn press_with(h: &mut Harness<'_, State>, at: Pos2, pressed: bool, button: PointerButton) {
    h.event(Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE });
    h.step();
}

fn click(h: &mut Harness<'_, State>, at: Pos2) {
    h.hover_at(at);
    press(h, at, true);
    press(h, at, false);
}

#[test]
fn a_sound_file_draws_as_a_waveform_and_plays_on_space() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, track) = opened(dir.path());
    let shape = SoundShape {
        rate: NonZeroU32::new(DEVICE_RATE).expect("not 0"),
        channels: NonZeroU16::MIN,
    };
    let device = Arc::new(FakeAudioOut::new(shape, 0, WAIT));
    let mut panel = TimelinePanel::default();
    panel.set_sound_out(device.clone(), Arc::new(ManualPlayClock::new()));
    let mut h = harness_of(commands, panel);
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    let lane = h.state().panel.lane_rect(track).expect("the clip's lane is on screen");
    h.snapshot_options("sound_track", &sw_ui_testkit::snapshot_options());

    click(&mut h, Pos2::new(lane.left() + lane.width() * 0.75, lane.center().y));
    h.key_press(Key::Space);
    h.step();
    assert!(h.state().panel.plays(), "Space on the clip plays it");
    h.step();
    assert!(h.state().panel.follows(), "a clip that plays turns follow on (TL-231)");
    assert_eq!(device.play(CALLBACK_SAMPLES), CALLBACK_SAMPLES, "the device takes the clip's sound");
    let peak = device.played().iter().fold(0.0f32, |peak, v| peak.max(v.abs()));
    // The resampler rings a little at each ramp's jump, past full scale.
    assert!((0.1..1.25).contains(&peak), "the ramps are heard, not silence: peak {peak}");

    h.key_press(Key::Space);
    h.step();
    assert!(!h.state().panel.plays(), "a second Space pauses it");
    h.step();
    assert!(!h.state().panel.follows(), "a paused clip lets the view rest");
}

/// A sound file's lane says it is sound, in what the file said of itself, not a bare series: its line on the name
/// and in its info window, and the window's rows of the file and its tags (FILE-6).
#[test]
fn a_sound_files_info_shows_it_as_sound_with_what_the_file_said() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let file = dir.path().join("ice.wav");
    let samples: Vec<i64> = (0..i64::from(RATE)).map(|k| (k % RAMP_SAMPLES) * 8 - 32_768).collect();
    Clip { rate: RATE, bytes: 2 }.wav_created(&file, &samples, "2026-12-18").expect("the clip written");
    let track = read_in(&commands, &file);
    let mut h = harness_of(commands, TimelinePanel::default());
    settle(&mut h);
    let head = h.state().panel.head_rect(track).expect("the clip's head is on screen");
    let line = "sound · WAV · 8 kHz · 16-bit · 1 channel";
    h.ctx.all_styles_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.hover_at(head.left_center() + egui::vec2(20.0, 0.0));
    h.run_steps(2);
    h.get_by_label(line);

    h.get_by_label("info on Sound").click();
    for _ in 0..40 {
        h.step();
        if h.query_by_label("pcm_s16le").is_some() {
            break;
        }
    }
    h.get_by_label(line);
    h.get_by_label("pcm_s16le");
    h.get_by_label("2026-12-18");
    assert!(h.query_by_label_contains("series ·").is_none(), "named sound, not a bare series");
}
