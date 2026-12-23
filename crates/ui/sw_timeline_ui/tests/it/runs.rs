//! A lane of several files' runs plays as one: from the cursor in whichever file covers it, silence over a gap, on
//! into the next file (FILE-7).

use crate::session::TestSession;
use crate::sound::{RATE, person_at_held, read};
use crate::{State, harness_of, settle};
use egui::{Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use eventfull_player::FakeAudioOut;
use eventfull_view::ManualPlayClock;
use std::num::{NonZeroU16, NonZeroU32};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{FileOpened, FilePathOwned, OntoStart, PROJECT_PATH_MAX, Session as _, Spill, Tapes as _};
use sw_api_types::{SessionTime, TrackId, TrackRef};
use sw_sound::SoundShape;
use sw_sound_testkit::Clip;
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The fake device's rate: the clip's, so no resampler blurs the edges between a file and the gap.
const DEVICE_RATE: u32 = RATE;
/// Samples the fake device takes at one callback: a tenth of a second.
const CALLBACK_SAMPLES: usize = 800;
/// Against a hang only.
const WAIT: Duration = Duration::from_secs(60);
/// Each file's length.
pub(crate) const FILE_NS: i64 = 1_500_000_000;
/// Where the first file starts: right of the lane heads, which cover the window's first seconds.
pub(crate) const FIRST_NS: i64 = 4_000_000_000;
/// The gap between the files: shorter than the idle stretch the axis folds, so a click can land in it.
const GAP_NS: i64 = 400_000_000;
/// Where the second file starts: [GAP_NS] after the first ends, past the session's time.
pub(crate) const SECOND_NS: i64 = FIRST_NS + FILE_NS + GAP_NS;
/// The first file's value, a quarter of full scale.
const FIRST: f32 = 0.25;
/// The second file's value, half of full scale.
const SECOND: f32 = 0.5;

/// The path of `file` as a command takes it.
fn path_of(file: &Path) -> FilePathOwned {
    let path = file.to_str().expect("a scratch path is text").to_owned();
    FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(path).expect("a short path"))
}

/// A 16-bit file of [FILE_NS] at [RATE] in `dir` holding `value` throughout.
fn clip(dir: &Path, name: &str, value: f32) -> FilePathOwned {
    let file = dir.join(name);
    #[expect(clippy::cast_possible_truncation, reason = "a quarter or half of full scale")]
    let sample = (f64::from(value) * 32_768.0) as i64;
    let samples = usize::try_from(i64::from(RATE) * FILE_NS / 1_000_000_000).expect("a short clip");
    Clip { rate: RATE, bytes: 2 }.wav(&file, &vec![sample; samples]).expect("the clip written");
    path_of(&file)
}

/// A session whose one sound lane holds two files: [FIRST] from [FIRST_NS], [SECOND] from [SECOND_NS], a gap between.
pub(crate) fn two_files(dir: &Path) -> (TestSession, TrackId) {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let served = commands.clone().served();
    let session = served.session();
    let cx = CallContext::local();
    let at = |ns| SessionTime::new(Nanos::new(ns));
    let first = futures_lite::future::block_on(session.tapes().open_sound(&cx, clip(dir, "first.wav", FIRST), Some(at(FIRST_NS)), false));
    let first = first.expect("opened");
    read(&commands, first.job);
    let (track, _) = sw_sound::sound_track(commands.captures().store(), first.run)
        .expect("readable")
        .expect("a sound track");
    let onto = TrackRef { run: first.run, track };
    let second = clip(dir, "second.wav", SECOND);
    let placed =
        futures_lite::future::block_on(session.tapes().open_file_onto(&cx, second, onto, OntoStart::At(at(SECOND_NS)), Spill::Ask));
    let FileOpened::Sound(placed) = placed.expect("placed") else {
        panic!("a sound, read at once")
    };
    read(&commands, placed.job);
    (commands, track)
}

/// The panel over a session of [two_files], settled, playing on a fake device.
pub(crate) fn panel(dir: &Path) -> (Harness<'static, State>, Arc<FakeAudioOut>, TrackId) {
    panel_on(dir, &ManualPlayClock::new())
}

/// [panel], its playhead moved by `clock` where no lane plays.
pub(crate) fn panel_on(dir: &Path, clock: &ManualPlayClock) -> (Harness<'static, State>, Arc<FakeAudioOut>, TrackId) {
    let (commands, track) = two_files(dir);
    let shape = SoundShape {
        rate: NonZeroU32::new(DEVICE_RATE).expect("not 0"),
        channels: NonZeroU16::MIN,
    };
    let device = Arc::new(FakeAudioOut::new(shape, 0, WAIT));
    let mut panel = TimelinePanel::default();
    panel.set_sound_out(device.clone(), Arc::new(ManualPlayClock::new()));
    panel.set_play_clock(Arc::new(clock.clone()));
    let mut h = harness_of(commands, panel);
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    (h, device, track)
}

/// Frames between two clicks, so egui takes them for two single clicks: over half a second at 60 frames a second.
const CLICK_APART_FRAMES: usize = 40;

/// Which of the window's timelines a click goes to.
pub(crate) type Pick = fn(&State) -> &TimelinePanel;

/// The window's first timeline.
pub(crate) fn first(s: &State) -> &TimelinePanel {
    &s.panel
}

/// Clicks the lane of `track` on the timeline `pick` gives at `x`, apart from the click before: where the click put
/// that timeline's cursor.
pub(crate) fn click_at(h: &mut Harness<'_, State>, (pick, track): (Pick, TrackId), x: f32) -> f64 {
    for _ in 0..CLICK_APART_FRAMES {
        h.step();
    }
    let lane = pick(h.state()).lane_rect(track).expect("the lane is on screen");
    let at = Pos2::new(x, lane.center().y);
    h.hover_at(at);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    #[expect(clippy::cast_precision_loss, reason = "a time of seconds")]
    let at = pick(h.state()).cursor().expect("a click puts the cursor").0 as f64;
    at
}

/// How near [cursor_at] puts the cursor to the time asked: well inside a file or the gap.
const NEAR_NS: i64 = GAP_NS / 4;
/// Clicks [cursor_at] takes at most.
const CLICKS_MAX: usize = 16;

/// Puts the cursor of the timeline `pick` gives within [NEAR_NS] of session time `ns` on the lane of `track`: the
/// clicks halve the lane until one lands near, as the axis need not be linear. Where the last click went.
pub(crate) fn cursor_at(h: &mut Harness<'_, State>, (pick, track): (Pick, TrackId), ns: i64) -> f32 {
    let lane = pick(h.state()).lane_rect(track).expect("the lane is on screen");
    let (mut left, mut right) = (lane.left(), lane.right());
    for _ in 0..CLICKS_MAX {
        let x = f32::midpoint(left, right);
        #[expect(clippy::cast_possible_truncation, reason = "a time of seconds")]
        let at = click_at(h, (pick, track), x) as i64;
        if (at - ns).abs() < NEAR_NS {
            return x;
        }
        if at < ns { left = x } else { right = x }
    }
    panic!("no click within {NEAR_NS} ns of {ns}");
}

/// Puts the cursor near session time `ns` with a click and plays: where the cursor stood when play began, and the
/// sound heard over `heard_ns` from there, a callback at a time.
fn play_from(h: &mut Harness<'_, State>, (device, track): (&FakeAudioOut, TrackId), ns: i64, heard_ns: i64) -> (i64, Vec<f32>) {
    cursor_at(h, (first, track), ns);
    let from = h.state().panel.cursor().expect("the click put the cursor").0;
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Space);
    h.step();
    assert!(h.state().panel.plays(), "Shift+Space plays the lane");
    let started = h.state().panel.cursor().expect("the playhead").0;
    assert_eq!(started, from, "play starts at the cursor");
    let samples = usize::try_from(heard_ns * i64::from(DEVICE_RATE) / 1_000_000_000).expect("a short span");
    let mut taken = 0;
    while taken < samples {
        let n = device.play(CALLBACK_SAMPLES.min(samples - taken));
        assert!(n > 0, "the lane plays on at {taken} samples");
        taken += n;
    }
    (from, device.played())
}

/// The value heard at session time `ns` when play began at `from`.
fn heard_at(played: &[f32], from: i64, ns: i64) -> f32 {
    let at = usize::try_from((ns - from) * i64::from(DEVICE_RATE) / 1_000_000_000).expect("after the start");
    *played.get(at).expect("heard that far")
}

/// The sample of 10 ms before and after `ns`: well inside what stands on either side of an edge.
fn around(ns: i64) -> (i64, i64) {
    (ns - 10_000_000, ns + 10_000_000)
}

/// From inside the second file, play starts there and plays the second file, not the lane's start.
#[test]
fn play_from_inside_the_second_file_starts_there() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, device, track) = panel(dir.path());
    let (from, played) = play_from(&mut h, (&device, track), SECOND_NS + FILE_NS / 4, FILE_NS / 4);
    assert!((SECOND_NS..SECOND_NS + FILE_NS).contains(&from), "the cursor stands in the second file: {from}");
    assert!(played.iter().all(|v| *v == SECOND), "the second file is heard throughout");
}

/// From the gap, play gives silence up to the second file, then the second file.
#[test]
fn play_from_the_gap_plays_silence_then_the_second_file() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, device, track) = panel(dir.path());
    let gap = FIRST_NS + FILE_NS + GAP_NS / 2;
    let (from, played) = play_from(&mut h, (&device, track), gap, SECOND_NS + FILE_NS / 4 - gap);
    assert!((FIRST_NS + FILE_NS..SECOND_NS).contains(&from), "the cursor stands in the gap: {from}");
    let (before, after) = around(SECOND_NS);
    assert_eq!(heard_at(&played, from, from), 0.0, "silence at the cursor");
    assert_eq!(heard_at(&played, from, before), 0.0, "silence up to the second file");
    assert_eq!(heard_at(&played, from, after), SECOND, "then the second file");
}

/// From the first file, play gives the first file, silence over the gap, and goes on into the second file.
#[test]
fn play_from_the_first_file_goes_on_across_the_gap_into_the_second() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, device, track) = panel(dir.path());
    let start = FIRST_NS + FILE_NS / 2;
    let (from, played) = play_from(&mut h, (&device, track), start, SECOND_NS + FILE_NS / 4 - start);
    assert!((FIRST_NS..FIRST_NS + FILE_NS).contains(&from), "the cursor stands in the first file: {from}");
    assert_eq!(heard_at(&played, from, from), FIRST, "the first file at the cursor");
    let (before, after) = around(FIRST_NS + FILE_NS);
    assert_eq!(heard_at(&played, from, before), FIRST, "the first file up to its end");
    assert_eq!(heard_at(&played, from, after), 0.0, "silence over the gap");
    let (before, after) = around(SECOND_NS);
    assert_eq!(heard_at(&played, from, before), 0.0, "silence up to the second file");
    assert_eq!(heard_at(&played, from, after), SECOND, "then the second file");
    h.step();
    assert!(h.state().panel.plays(), "still playing past the gap");
}
