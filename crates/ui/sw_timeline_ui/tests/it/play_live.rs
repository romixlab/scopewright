//! A sound card's take plays behind its own recording (TL-376): play waits at the newest sample, goes on as more is
//! recorded, and ends where the take ended. The card delivers block by block and the sound device takes samples only as
//! the test says.

use crate::record::Bench;
use crate::sound::{press_with, read_with};
use crate::sound_card::{Blocks, plug_card, record_card, stop, take};
use crate::{State, harness_of, settle};
use egui::{Key, PointerButton, Pos2};
use egui_kittest::Harness;
use eventfull_player::FakeAudioOut;
use eventfull_view::ManualPlayClock;
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{FilePathOwned, PROJECT_PATH_MAX, Session as _, Tapes as _};
use sw_api::sw_view_api::View as _;
use sw_api_types::{SessionTime, TrackId, TrackRef};
use sw_sound::SoundShape;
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
    delivered: i64,
}

impl Rig {
    /// The card records from second 1 of the session and has delivered 3 s.
    fn new() -> Self {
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
        bench.clock.now_ns.store(S, Ordering::SeqCst);
        record_card(&bench);
        let mut rig = Self { bench, h, device, blocks, delivered: 0 };
        rig.deliver(300);
        settle(&mut rig.h);
        rig
    }

    /// The card delivers its next `count` blocks, the session's time with them.
    fn deliver(&mut self, count: usize) {
        for _ in 0..count {
            self.delivered += 1;
            self.bench.clock.now_ns.store(S + self.delivered * BLOCK_NS, Ordering::SeqCst);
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
        let at = (S + self.delivered * BLOCK_NS) as f64 / S as f64 - back;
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

/// FILE-19: a track left out by the command is silent at once, and heard again once it is let back in.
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
        rig.device.played().iter().any(|v| *v != 0.0)
    };
    assert!(heard_with(&[]), "the take is heard");
    assert!(!heard_with(&[track]), "left out, it is silent");
    assert!(heard_with(&[]), "let back in, it is heard");
}

/// FILE-19: a take that still records and a file on another track are heard together.
#[test]
fn a_take_that_records_plays_together_with_a_file() {
    const FILE: f32 = 0.25;
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut rig = Rig::new();
    let file = dir.path().join("steady.wav");
    // five seconds, over all that the card has recorded
    Clip { rate: 48_000, bytes: 2 }.wav(&file, &[8_192; 5 * 48_000]).expect("the clip written");
    let path = file.to_str().expect("a scratch path is text").to_owned();
    let path = FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(path).expect("a short path"));
    let served = rig.bench.commands.clone().served();
    let (cx, at) = (CallContext::local(), Some(SessionTime::new(Nanos::new(0))));
    let opened = rig
        .bench
        .run(async { served.session().tapes().open_sound(&cx, path, at, false).await })
        .expect("opened");
    read_with(&rig.bench.commands, opened.job, || rig.bench.run(tokio::task::yield_now()));
    settle(&mut rig.h);
    rig.play_from(2.0);
    assert!(rig.plays(), "Space plays them");

    let take = TrackRef { run: take(&rig.bench), track: rig.track() };
    let mut heard_with = |out: &[TrackRef]| {
        let out = MaxLen::new(out.to_vec()).expect("few tracks");
        rig.bench.run(served.view().silence(&cx, out)).expect("set");
        rig.h.step();
        rig.device.clear_played();
        assert_eq!(rig.device.play(CALLBACK_SAMPLES), CALLBACK_SAMPLES, "it plays on");
        rig.h.step();
        rig.device.played()
    };
    assert!(heard_with(&[take]).iter().all(|value| *value == FILE), "the file alone, as loud as it is");
    assert!(heard_with(&[]).iter().any(|value| *value != FILE), "the take is heard with it");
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
