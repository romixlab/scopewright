//! A sound card's take plays behind its own recording (TL-376): play waits at the newest sample, goes on as more is
//! recorded, and ends where the take ended. The card delivers block by block and the sound device takes samples only as
//! the test says.

use crate::record::Bench;
use crate::runs::{cursor_at, first};
use crate::sound::{press_with, read_with};
use crate::sound_card::{Blocks, plug_card, record_card, stop, take};
use crate::{State, harness_of, settle};
use egui::{Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use eventfull_player::{AudioOut as _, FakeAudioOut};
use eventfull_time::{Tick, TickSpan};
use eventfull_view::ManualPlayClock;
use std::num::{NonZeroU16, NonZeroU32};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{FilePathOwned, PROJECT_PATH_MAX, Session as _, Tapes as _};
use sw_api::sw_view_api::View as _;
use sw_api_types::{SessionTime, TrackId, TrackRef};
use sw_sound::{LaneSound, SoundRead as _, SoundShape, SoundStream as _, TimelineMix, endless_patience};
use sw_sound_testkit::Clip;
use sw_timeline_ui::TimelinePanel;
use ve_widget::Widget as _;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

const S: i64 = 1_000_000_000;
/// A block of the fake card.
const BLOCK_NS: i64 = S / 100;
/// What the fake sound device takes at one callback: a tenth of a second.
const CALLBACK_SAMPLES: usize = 4_800;
/// Values of both channels over which a changed sound takes over from the one before: 10 ms.
const FADE_VALUES: usize = 2 * 480;
/// What the file beside the card's take holds throughout, exact in 16 bits.
const FILE: f32 = 0.25;
/// More callbacks than the sound recorded in a test fills.
const CALLBACKS_MAX: usize = 60;
/// Against a hang only: the player's reader fills the feed long before.
const WAIT: Duration = Duration::from_secs(60);

/// The panel over a session whose card records, and the sound device it plays on.
struct Rig {
    bench: Bench,
    h: Harness<'static, State>,
    device: Arc<FakeAudioOut>,
    blocks: Blocks,
    /// The session time the card records from.
    began: i64,
    delivered: i64,
}

impl Rig {
    /// The card records from second 1 of the session and has delivered 3 s.
    fn new() -> Self {
        let mut rig = Self::at_rest();
        rig.record_from(S);
        rig.deliver(300);
        settle(&mut rig.h);
        rig
    }

    /// The card is plugged in and does not record yet.
    fn at_rest() -> Self {
        let bench = Bench::new();
        let shape = SoundShape {
            rate: NonZeroU32::new(48_000).expect("not 0"),
            channels: NonZeroU16::new(2).expect("not 0"),
        };
        let device = Arc::new(FakeAudioOut::new(shape, 0, WAIT));
        let mut panel = TimelinePanel::default();
        panel.set_sound_out(device.clone(), Arc::new(ManualPlayClock::new()));
        let mut h = harness_of(bench.commands.clone(), panel);
        settle(&mut h);
        let [blocks] = plug_card(&bench);
        Self { bench, h, device, blocks, began: 0, delivered: 0 }
    }

    /// The card records from session time `ns` on.
    fn record_from(&mut self, ns: i64) {
        self.bench.clock.now_ns.store(ns, Ordering::SeqCst);
        record_card(&self.bench);
        self.began = ns;
    }

    /// Opens a file of five seconds of [FILE] at session time 0: its track.
    fn open_file(&mut self, dir: &Path) -> TrackId {
        let file = dir.join("steady.wav");
        Clip { rate: 48_000, bytes: 2 }.wav(&file, &[8_192; 5 * 48_000]).expect("the clip written");
        let path = file.to_str().expect("a scratch path is text").to_owned();
        let path = FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(path).expect("a short path"));
        let served = self.bench.commands.clone().served();
        let (cx, at) = (CallContext::local(), Some(SessionTime::new(Nanos::new(0))));
        let opened = self.bench.run(async { served.session().tapes().open_sound(&cx, path, at, false).await });
        let opened = opened.expect("opened");
        read_with(&self.bench.commands, opened.job, || self.bench.run(tokio::task::yield_now()));
        settle(&mut self.h);
        let found = sw_sound::sound_track(self.bench.commands.captures().store(), opened.run).expect("readable");
        found.expect("a sound track").0
    }

    /// The card delivers its next `count` blocks, the session's time with them.
    fn deliver(&mut self, count: usize) {
        for _ in 0..count {
            self.delivered += 1;
            self.bench.clock.now_ns.store(self.began + self.delivered * BLOCK_NS, Ordering::SeqCst);
            self.blocks.deliver();
        }
    }

    /// The track of the card's samples.
    fn track(&self) -> TrackId {
        let run = take(&self.bench);
        let snapshot = self.bench.commands.captures().store().snapshot().expect("the store is readable");
        let held = snapshot.runs.get(&run).expect("the take is written");
        *held.series.keys().next().expect("the card's samples")
    }

    /// Puts the playhead `back` seconds before the newest sample, on the card's lane, and presses Space.
    fn play_from(&mut self, back: f64) {
        #[expect(clippy::cast_precision_loss, reason = "a few seconds")]
        let at = (self.began + self.delivered * BLOCK_NS) as f64 / S as f64 - back;
        let panel = &self.h.state().panel;
        let lane = panel.lane_rect(self.track()).expect("the card's lane is on screen");
        let window = panel.window().expect("the view is drawn");
        #[expect(clippy::cast_possible_truncation, reason = "a place on screen")]
        let part = ((at - window.start().get()) / window.span().get()) as f32;
        assert!((0.0..1.0).contains(&part), "{at} s is in the window: {window:?}");
        let at = Pos2::new(lane.left() + lane.width() * part, lane.center().y);
        self.h.hover_at(at);
        press_with(&mut self.h, at, true, PointerButton::Primary);
        press_with(&mut self.h, at, false, PointerButton::Primary);
        self.h.key_press(Key::Space);
        self.h.run_steps(2);
    }

    /// The device takes sound, a frame after each callback, until it gets less than it asked for: the samples taken.
    fn play_on(&mut self) -> usize {
        let mut taken = 0;
        for _ in 0..CALLBACKS_MAX {
            let got = self.device.play(CALLBACK_SAMPLES);
            taken += got;
            self.h.step();
            if got < CALLBACK_SAMPLES {
                return taken;
            }
        }
        panic!("it played {taken} samples, more than were recorded");
    }

    /// Whether the device gets sound again, once the player's reader has read on.
    fn goes_on(&mut self) -> bool {
        let since = Instant::now();
        while since.elapsed() < WAIT {
            if self.device.play(CALLBACK_SAMPLES) > 0 {
                return true;
            }
            self.h.step();
            std::thread::yield_now();
        }
        false
    }

    fn plays(&self) -> bool {
        self.h.state().panel.plays()
    }
}

#[test]
fn a_take_is_heard_behind_its_own_recording() {
    let mut rig = Rig::new();
    rig.play_from(1.0);
    assert!(rig.plays(), "Space on a take that records plays it");
    let led = rig.h.state().panel.frame_spec().led;
    assert!(
        led.is_some_and(|(_, said)| said.contains("records while sound plays")),
        "it says what a microphone may do"
    );

    let taken = rig.play_on();
    assert!((24_000..=48_000).contains(&taken), "up to the newest sample, about a second: {taken}");
    let played = rig.device.played();
    let peak = played.iter().fold(0.0f32, |peak, v| peak.max(v.abs()));
    assert!(peak > 0.1, "the card's samples are heard, not silence: peak {peak}");
    assert!(rig.plays(), "at the newest sample it waits, it does not pause");
    assert_eq!(rig.device.play(CALLBACK_SAMPLES), 0, "nothing is left to play");

    rig.deliver(100);
    rig.h.step();
    assert!(rig.goes_on(), "it goes on with what was recorded meanwhile");
    assert_eq!(rig.h.state().panel.error(), None);

    stop(&rig.bench);
    rig.h.step();
    for _ in 0..CALLBACKS_MAX {
        rig.device.play(CALLBACK_SAMPLES);
        rig.h.step();
    }
    assert!(!rig.plays(), "it pauses where the take ended");
    assert_eq!(rig.h.state().panel.error(), None);
}

/// FILE-19: a track left out by the command fades out at once, and is heard again once it is let back in.
#[test]
fn a_track_left_out_by_command_is_silent_at_once() {
    let mut rig = Rig::new();
    rig.play_from(2.0);
    let track = TrackRef { run: take(&rig.bench), track: rig.track() };
    let served = rig.bench.commands.clone().served();
    let mut heard_with = |out: &[TrackRef]| {
        let out = MaxLen::new(out.to_vec()).expect("few tracks");
        rig.bench.run(served.view().silence(&CallContext::local(), out)).expect("set");
        rig.h.step();
        rig.device.clear_played();
        assert_eq!(rig.device.play(CALLBACK_SAMPLES), CALLBACK_SAMPLES, "it plays on");
        rig.h.step();
        rig.device.played().iter().skip(FADE_VALUES).any(|v| *v != 0.0)
    };
    assert!(heard_with(&[]), "the take is heard");
    assert!(!heard_with(&[track]), "left out, it is silent");
    assert!(heard_with(&[]), "let back in, it is heard");
}

/// FILE-19: a take that still records and a file on another track are heard together.
#[test]
fn a_take_that_records_plays_together_with_a_file() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut rig = Rig::new();
    // over all that the card has recorded
    rig.open_file(dir.path());
    rig.play_from(2.0);
    assert!(rig.plays(), "Space plays them");

    let take = TrackRef { run: take(&rig.bench), track: rig.track() };
    let served = rig.bench.commands.clone().served();
    let cx = CallContext::local();
    let mut heard_with = |out: &[TrackRef]| {
        let out = MaxLen::new(out.to_vec()).expect("few tracks");
        rig.bench.run(served.view().silence(&cx, out)).expect("set");
        rig.h.step();
        rig.device.clear_played();
        assert_eq!(rig.device.play(CALLBACK_SAMPLES), CALLBACK_SAMPLES, "it plays on");
        rig.h.step();
        rig.device.played().split_off(FADE_VALUES)
    };
    assert!(heard_with(&[take]).iter().all(|value| *value == FILE), "the file alone, as loud as it is");
    assert!(heard_with(&[]).iter().any(|value| *value != FILE), "the take is heard with it");
}

/// What all sound tracks of `rig` give together from `from` on, `values` of both channels.
fn together(rig: &Rig, from: Tick, values: usize) -> Vec<f32> {
    let lanes = LaneSound::all(&rig.bench.commands.captures()).expect("the lanes read");
    let threads = |_name: &str, work: Box<dyn FnOnce() + Send>| {
        std::thread::spawn(work);
        Ok(())
    };
    let mix = TimelineMix::new(lanes, Arc::new(threads), endless_patience()).expect("lanes");
    let end = mix.reach().expect("lanes").now().span.end();
    let span = TickSpan::new(from, end).expect("before the newest sample");
    let mut sound = mix.sound();
    let mut stream = sound.sound(span, rig.device.shape()).expect("a stream");
    let mut heard = vec![0.0; values];
    let mut read = 0;
    while read < values {
        let more = stream.read(&mut heard[read..]).expect("a read");
        assert!(more > 0, "the tracks end after {read} values");
        read += more;
    }
    heard
}

/// FILE-19: a recording that begins while a file plays, less than half a second ahead of the playhead, within what the
/// player had read already: it is heard from its first sample, and the file has no gap.
#[test]
fn a_take_that_begins_as_a_file_plays_is_heard_from_its_start() {
    const BEGINS_NS: i64 = 4 * S;
    const CALLBACKS: usize = 6;
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut rig = Rig::at_rest();
    let file = rig.open_file(dir.path());
    rig.bench.clock.now_ns.store(BEGINS_NS, Ordering::SeqCst);
    cursor_at(&mut rig.h, (first, file), BEGINS_NS - 3 * S / 10);
    let from = rig.h.state().panel.cursor().expect("the click put the cursor");
    rig.h.key_press_modifiers(Modifiers::SHIFT, Key::Space);
    rig.h.run_steps(2);
    assert!(rig.plays(), "Shift+Space plays the file");
    rig.device.clear_played();
    assert_eq!(rig.device.play(CALLBACK_SAMPLES), CALLBACK_SAMPLES);
    rig.h.step();

    rig.record_from(BEGINS_NS);
    rig.deliver(100);
    rig.h.step();
    for _ in 1..CALLBACKS {
        assert_eq!(rig.device.play(CALLBACK_SAMPLES), CALLBACK_SAMPLES, "it plays on");
        rig.h.step();
    }
    let played = rig.device.played();
    let expected = together(&rig, from, played.len());
    let begins = |heard: &[f32]| heard.iter().position(|value| *value != FILE).map(|value| value / 2);
    let start = begins(&expected).expect("the take is among them");
    let ahead = CALLBACK_SAMPLES + FADE_VALUES..5 * CALLBACK_SAMPLES;
    assert!(ahead.contains(&start), "the take begins within what was read ahead: {start} samples on");
    assert_eq!(begins(&played), Some(start), "it is heard from its first sample");
    let differs = played.iter().zip(&expected).position(|(heard, value)| (heard - value).abs() > 1e-4);
    assert_eq!(differs, None, "and as it was recorded, together with the file");
    assert_eq!(rig.h.state().panel.error(), None);
}

/// What plays never holds the card: every block is written while the sound device stands still.
#[test]
fn a_play_that_stands_never_holds_the_recording() {
    let mut rig = Rig::new();
    rig.play_from(1.0);
    assert!(rig.plays(), "it plays");
    // each returns only once the take wrote the block
    rig.deliver(200);
    rig.h.step();
    let captures = rig.bench.commands.captures();
    assert!(captures.store().is_written(take(&rig.bench)), "the card still records");
    assert!(rig.plays(), "and it still plays");
}
