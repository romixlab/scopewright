//! Play over a session like the demo project: a recording, a sound file's lane after it, a second recording after
//! that. Play goes from one into the next and on to the end, and neither the playhead nor the window jumps.

use crate::record::Bench;
use crate::sound::{RATE, read_with};
use crate::{State, harness_of, settle};
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use eventfull_player::FakeAudioOut;
use eventfull_time::FloatSecs;
use eventfull_view::ManualPlayClock;
use std::num::{NonZeroU16, NonZeroU32};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{FilePathOwned, PROJECT_PATH_MAX, Session as _, Tapes as _};
use sw_api::sw_view_api::{StretchJump, View as _};
use sw_api_types::SessionTime;
use sw_capture_api::Capture as _;
use sw_sound::SoundShape;
use sw_sound_testkit::Clip;
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::{Fixed, Nanos};

/// Nanoseconds in a second.
const SEC_NS: i64 = 1_000_000_000;
/// Between two samples of a recording.
const SAMPLE_NS: i64 = 100_000_000;
/// The first recording, the sound and the second recording: start and end.
const FIRST_NS: (i64, i64) = (SEC_NS, 2 * SEC_NS);
const SOUND_NS: (i64, i64) = (3 * SEC_NS, 4 * SEC_NS);
const SECOND_NS: (i64, i64) = (5 * SEC_NS, 6 * SEC_NS);
/// Frames of play a second.
const FRAMES: u32 = 50;
/// Samples the fake device takes in a frame.
const FRAME_SAMPLES: usize = (RATE / FRAMES) as usize;
/// How far the playhead goes in a frame of play in real time.
const FRAME_NS: i64 = SEC_NS / FRAMES as i64;
/// Against a hang only.
const WAIT: Duration = Duration::from_secs(60);
/// The most frames a play takes: twice the session.
const FRAMES_MAX: u32 = 12 * FRAMES;
/// The furthest the window may move in a frame, in its own widths: well under a page, well over a scroll.
const WINDOW_STEP_MAX: f64 = 0.06;

/// Every start and end of the three, in order.
const EDGES: [i64; 6] = [FIRST_NS.0, FIRST_NS.1, SOUND_NS.0, SOUND_NS.1, SECOND_NS.0, SECOND_NS.1];
/// Frames that hold a glide of the window.
const GLIDE_FRAMES: usize = 30;

/// The timeline over the three, the clock of its playhead and the sound device.
struct Desk {
    h: Harness<'static, State>,
    clock: ManualPlayClock,
    device: Arc<FakeAudioOut>,
    bench: Bench,
}

/// A frame of play: where the playhead stands and what the window shows, seconds of session time.
#[derive(Debug, Clone, Copy)]
struct Seen {
    playhead_ns: i64,
    from_s: f64,
    span_s: f64,
}

/// Records pw0's current over `span`.
fn record(bench: &Bench, (from, to): (i64, i64)) {
    bench.clock.hold(from);
    let tape = bench.record(&["plug.current"]);
    for (nth, at) in (from + 1..=to).step_by(usize::try_from(SAMPLE_NS).expect("a step")).enumerate() {
        let current = i32::try_from(nth).expect("few samples");
        bench.send(tape, at, |pw0| pw0.plug().measure(Fixed::new(100 * current)));
    }
    bench.clock.hold(to);
    bench
        .run(async { bench.commands.clone().served().capture().stop(&CallContext::local(), None).await })
        .expect("it records");
}

/// Opens the sound file at `file` where the sound goes, and reads it.
fn open(bench: &Bench, file: &Path) {
    let path = file.to_str().expect("a scratch path is text").to_owned();
    let path = FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(path).expect("a short path"));
    let served = bench.commands.clone().served();
    let start = Some(SessionTime::new(Nanos::new(SOUND_NS.0)));
    let opened = bench
        .run(async { served.session().tapes().open_sound(&CallContext::local(), path, start, false).await })
        .expect("opened");
    read_with(&bench.commands, opened.job, || bench.run(tokio::task::yield_now()));
}

impl Desk {
    fn new(dir: &Path) -> Self {
        let bench = Bench::new();
        record(&bench, FIRST_NS);
        let file = dir.join("tone.wav");
        let samples = usize::try_from(RATE).expect("a second of samples");
        Clip { rate: RATE, bytes: 2 }.wav(&file, &vec![8_192; samples]).expect("the clip written");
        bench.clock.hold(SOUND_NS.1);
        open(&bench, &file);
        record(&bench, SECOND_NS);
        let shape = SoundShape {
            rate: NonZeroU32::new(RATE).expect("not 0"),
            channels: NonZeroU16::MIN,
        };
        let device = Arc::new(FakeAudioOut::new(shape, 0, WAIT));
        let clock = ManualPlayClock::new();
        let mut panel = TimelinePanel::default();
        panel.set_sound_out(device.clone(), Arc::new(clock.clone()));
        panel.set_play_clock(Arc::new(clock.clone()));
        let mut h = harness_of(bench.commands.clone(), panel);
        h.state_mut().bar = true;
        settle(&mut h);
        Self { h, clock, device, bench }
    }

    fn seen(&self) -> Seen {
        let panel = &self.h.state().panel;
        let window = panel.window().expect("the view is drawn");
        #[expect(clippy::cast_precision_loss, reason = "a few seconds")]
        let anchor_s = window.anchor().tick.0 as f64 / 1e9;
        Seen {
            playhead_ns: panel.cursor().map_or(i64::MIN, |at| at.0),
            from_s: anchor_s + window.start().get(),
            span_s: window.span().get(),
        }
    }

    /// A frame of real time.
    fn frame(&mut self) -> Seen {
        if self.h.state().panel.plays() {
            self.device.play(FRAME_SAMPLES);
        }
        self.clock.step(FloatSecs::of(1.0 / f64::from(FRAMES)));
        self.h.step();
        self.seen()
    }

    /// Whether play is asked for, as the bar shows it.
    fn playing(&self) -> bool {
        use egui_kittest::kittest::Queryable as _;
        self.h.query_by_role_and_label(egui::accesskit::Role::Button, "Pause").is_some()
    }

    fn key(&mut self, key: Key) {
        self.h.key_press(key);
        self.h.run_steps(2);
    }

    fn shift(&mut self, key: Key) {
        self.h.key_press_modifiers(Modifiers::SHIFT, key);
        self.h.run_steps(2);
    }

    fn ctrl_shift(&mut self, key: Key) {
        self.h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, key);
        self.h.run_steps(2);
    }

    /// Asks for a jump as an agent does, and gives the timeline the frames to take it.
    fn jump(&mut self, to: StretchJump) -> i64 {
        let served = self.bench.commands.clone().served();
        self.bench
            .run(async { served.view().jump_stretch(&CallContext::local(), to).await })
            .expect("asked");
        self.h.run_steps(3);
        self.seen().playhead_ns
    }

    /// Puts the playhead at the `nth` start or end of the three, and lets the window get there.
    fn put(&mut self, nth: usize) {
        is_near(self.jump(StretchJump::Start), EDGES[0]);
        for edge in EDGES.into_iter().take(nth + 1).skip(1) {
            is_near(self.jump(StretchJump::Next), edge);
        }
        self.h.run_steps(GLIDE_FRAMES);
    }

    /// Plays until it stops: every frame.
    fn play_out(&mut self) -> Vec<Seen> {
        let mut frames = vec![self.seen()];
        for _ in 0..FRAMES_MAX {
            frames.push(self.frame());
            if !self.playing() {
                self.h.run_steps(2);
                frames.push(self.seen());
                return frames;
            }
        }
        panic!("play did not stop: {:?}", frames.last());
    }
}

/// The playhead at `at` stands at `edge`, up to a sample of the recording.
#[track_caller]
fn is_near(at: i64, edge: i64) {
    assert!((at - edge).abs() <= SAMPLE_NS, "at {edge}: {at}");
}

/// No frame moves the playhead by more than two frames of time, nor the window by a visible jump.
fn is_smooth(frames: &[Seen]) {
    for pair in frames.windows(2) {
        let [a, b] = pair else { continue };
        let moved = (b.playhead_ns - a.playhead_ns).abs();
        assert!(moved <= 2 * FRAME_NS + 1, "the playhead jumps by {moved} ns: {a:?} to {b:?}");
        let window = (b.from_s - a.from_s).abs() / a.span_s;
        assert!(window <= WINDOW_STEP_MAX, "the window jumps by {window} of its width: {a:?} to {b:?}");
    }
}

/// Play from before everything goes over the sound lane and on through the later recording, to the session's end.
#[test]
fn play_goes_through_the_sound_lane_to_the_end() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut desk = Desk::new(dir.path());
    desk.shift(Key::Space);
    let frames = desk.play_out();
    assert_eq!(desk.h.state().panel.error(), None);
    assert!(frames.last().expect("frames").playhead_ns >= SECOND_NS.1, "to the end: {:?}", frames.last());
    is_smooth(&frames);
}

/// Play pressed again at any stop starts: at the sound lane's end it goes on, at the session's end it begins anew.
#[test]
fn play_starts_again_at_every_stop() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut desk = Desk::new(dir.path());
    desk.put(3);
    desk.shift(Key::Space);
    assert!(desk.playing(), "it plays on from the lane's end");
    let end = desk.play_out();
    assert!(end.last().expect("frames").playhead_ns >= SECOND_NS.1, "to the end: {:?}", end.last());
    desk.shift(Key::Space);
    assert!(desk.playing(), "it begins again");
    let at = desk.frame().playhead_ns;
    assert!(at < FIRST_NS.1, "at the beginning: {at}");
}

/// Playing backwards goes through the sound lane's start and on to the first recording.
#[test]
fn play_backwards_goes_through_the_sound_lane() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut desk = Desk::new(dir.path());
    desk.put(4);
    desk.key(Key::J);
    let frames = desk.play_out();
    assert_eq!(desk.h.state().panel.error(), None);
    assert!(frames.last().expect("frames").playhead_ns <= FIRST_NS.0, "to the start: {:?}", frames.last());
    is_smooth(&frames);
}

/// A play to a stretch's end stops at each recording's end in turn, the sound's too.
#[test]
fn a_stretch_play_stops_at_every_recordings_end() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut desk = Desk::new(dir.path());
    desk.put(0);
    for (name, end) in [("first", FIRST_NS.1), ("sound", SOUND_NS.1), ("second", SECOND_NS.1)] {
        desk.key(Key::Space);
        assert!(desk.playing(), "it plays to the end of the {name}");
        let frames = desk.play_out();
        let at = frames.last().expect("frames").playhead_ns;
        is_near(at, end);
        is_smooth(&frames);
    }
}

/// Shift+Space during a play to a recording's end goes on past the end without a stop, into the sound's lane and out of
/// it; Space pauses it.
#[test]
fn a_stretch_play_goes_on_to_the_end_when_asked() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut desk = Desk::new(dir.path());
    for from in [0, 2] {
        desk.put(from);
        desk.key(Key::Space);
        for _ in 0..3 {
            desk.frame();
        }
        assert!(desk.playing(), "to the recording's end");
        desk.shift(Key::Space);
        let frames = desk.play_out();
        assert!(frames.last().expect("frames").playhead_ns >= SECOND_NS.1, "to the end: {:?}", frames.last());
        is_smooth(&frames);
    }
    desk.put(0);
    desk.shift(Key::Space);
    assert!(desk.playing());
    desk.key(Key::Space);
    assert!(!desk.playing(), "Space pauses it");
}

/// The jumps go over the ends of the recordings one by one, both ways, and an agent's command does as the key.
#[test]
fn the_jumps_go_from_edge_to_edge() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut desk = Desk::new(dir.path());
    let start = desk.jump(StretchJump::Start);
    is_near(start, EDGES[0]);
    for edge in EDGES.into_iter().skip(1) {
        desk.shift(Key::CloseBracket);
        is_near(desk.seen().playhead_ns, edge);
    }
    for edge in EDGES.into_iter().rev().skip(1) {
        is_near(desk.jump(StretchJump::Previous), edge);
    }
    assert_eq!(desk.seen().playhead_ns, start, "repeated, it ends at the session's start");
    assert_eq!(desk.jump(StretchJump::Previous), start, "there is nothing before it");
    is_near(desk.jump(StretchJump::NextOnAnyLane), EDGES[1]);
    desk.ctrl_shift(Key::CloseBracket);
    is_near(desk.seen().playhead_ns, EDGES[2]);
    is_near(desk.jump(StretchJump::PreviousOnAnyLane), EDGES[1]);
    desk.ctrl_shift(Key::OpenBracket);
    assert_eq!(desk.seen().playhead_ns, start);
}
