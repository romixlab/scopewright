//! An XY view popped out into an OS window of its own (PLAT-8): it follows the timeline while the timeline's window is
//! hidden, on another workspace or minimized, where only the widget's logic runs, and slowly. No real time decides:
//! the playhead moves by a clock the test holds, and each window draws when the test says.

use crate::session::TestSession;
use crate::sound::{RATE, SECONDS, opened_with, person_at_held};
use crate::transport::{PAUSE, PLAY, play_on, playhead, press, put_playhead, window};
use crate::xy::{Growing, growing};
use crate::{Page, State, harness_of, settle};
use egui::ViewportId;
use egui_kittest::Harness;
use eventfull_player::FakeAudioOut;
use eventfull_time::FloatSecs;
use eventfull_view::ManualPlayClock;
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use sw_across::{Across, Joined};
use sw_api_types::TrackPair;
use sw_sound::SoundShape;
use sw_timeline_ui::{BACK, NEXT, STOP, TimelinePanel, XyWidget};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ve_widget::Widget as _;
use ve_widget::context::Context;

/// Frames in which a window at rest asks for no other.
const REST_FRAMES: usize = 32;
/// Samples of the run on each track: five seconds of them.
const RUN_SAMPLES: usize = 40_000;
/// How far a cursor drawn may lie off the one asked for: a step of the clock in f64 seconds, rounded to a tick.
const ROUND_NS: i64 = 1_000;
/// The fake sound device's rate.
const DEVICE_RATE: u32 = 48_000;
/// Samples the device takes at one callback: a tenth of a second.
const CALLBACK_SAMPLES: usize = 4_800;
/// Against a hang only: the player fills its feed long before.
const HANG: Duration = Duration::from_secs(60);

/// An OS window with an XY view alone, beside the one of the harness.
struct Popped {
    ctx: egui::Context,
    cx: Context,
    xy: XyWidget,
    /// How often the window was woken.
    woken: Arc<AtomicU64>,
    /// How long the last frame lets the window wait for the next.
    waits: Duration,
    _joined: Joined,
}

impl Popped {
    /// The view of `pair` in a window that shares with the one of `h`, drawn until it rests.
    fn beside(h: &Harness<'static, State>, commands: &TestSession, pair: TrackPair) -> Self {
        let ctx = egui::Context::default();
        // as the app does in each window it opens; there from the next frame on
        ctx.run_ui(egui::RawInput::default(), |ui| {
            eventfull_timeline::theme::install_fonts(ui.ctx());
        })
        .textures_delta
        .clear();
        let joined = Across::of(&h.ctx).join(&ctx);
        let woken = Arc::new(AtomicU64::new(0));
        let count = Arc::clone(&woken);
        ctx.set_request_repaint_callback(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        let (runtime, _calls) = Runtime::manual(Wake::None, Settings::default());
        let cx = sw_panels::context(commands.clone().into_commands(), runtime, (ctx.clone(), None));
        let mut xy = XyWidget::on(pair);
        xy.init(&cx);
        let mut popped = Self { ctx, cx, xy, woken, waits: Duration::ZERO, _joined: joined };
        popped.rest();
        assert_eq!(popped.xy.error(), None);
        popped
    }

    /// Draws a frame of the window; where it shows the cursor, nanoseconds of session time.
    fn draw(&mut self) -> Option<i64> {
        let size = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0));
        let input = egui::RawInput { screen_rect: Some(size), ..egui::RawInput::default() };
        let (xy, cx) = (&mut self.xy, &self.cx);
        let mut out = self.ctx.run_ui(input, |ui| {
            xy.logic(cx);
            xy.ui(ui, cx, egui::Id::unique("popped"));
        });
        out.textures_delta.clear();
        self.waits = out.viewport_output.get(&ViewportId::ROOT).map_or(Duration::MAX, |out| out.repaint_delay);
        self.xy.cursor().map(|tick| tick.0)
    }

    /// Draws until the window asks for no other frame.
    fn rest(&mut self) {
        for _ in 0..REST_FRAMES {
            self.draw();
            if !self.waits.is_zero() {
                return;
            }
        }
        panic!("the window draws on without a change");
    }

    /// Whether the window draws again after `f`: `f` wakes it, or it draws on by itself; egui tells of no second wish
    /// for one frame.
    fn draws_after(&self, f: impl FnOnce()) -> bool {
        let draws_on = self.waits.is_zero();
        self.wakes(f) || draws_on
    }

    /// Whether `f` wakes the window.
    fn wakes(&self, f: impl FnOnce()) -> bool {
        let before = self.woken.load(Ordering::Relaxed);
        f();
        self.woken.load(Ordering::Relaxed) > before
    }
}

/// A run of [RUN_SAMPLES] on `clock` with the playhead put in it, in a window that then hides, and an XY view of its two
/// tracks popped out.
fn hidden(clock: &ManualPlayClock) -> (Harness<'static, State>, Popped) {
    let (actors, held) = person_at_held();
    let commands = TestSession::new(actors, held);
    let Growing { capture, mut x, mut y, pair } = growing(commands.captures().begin(1).expect("a run"));
    let samples = vec![0.5_f32; RUN_SAMPLES];
    x.push_samples(&samples).expect("written");
    y.push_samples(&samples).expect("written");
    drop((x, y));
    capture.close().expect("closed");
    let mut h = window(commands.clone(), clock);
    put_playhead(&mut h);
    let popped = Popped::beside(&h, &commands, pair);
    h.state_mut().page = Page::Away;
    h.run_steps(3);
    (h, popped)
}

/// What the hidden timeline does to its playhead wakes the window that shows it, and shows there.
#[test]
fn the_view_follows_what_a_hidden_timeline_does() {
    let clock = ManualPlayClock::new();
    let (mut h, mut popped) = hidden(&clock);
    assert!(popped.wakes(|| press(&mut h, PLAY)), "a play wakes the window");
    for button in [NEXT, BACK, PAUSE] {
        popped.draw();
        assert!(popped.draws_after(|| press(&mut h, button)), "{button} is drawn");
        assert_eq!(popped.draw(), Some(playhead(&h)), "{button} shows");
    }
    for button in [NEXT, BACK] {
        popped.rest();
        let before = playhead(&h);
        assert!(popped.wakes(|| press(&mut h, button)), "{button} wakes the window at rest, from {before}");
        assert_eq!(popped.draw(), Some(playhead(&h)), "{button} shows");
    }
    let began = playhead(&h);
    press(&mut h, PLAY);
    popped.draw();
    clock.step(FloatSecs::of(0.1));
    assert!(popped.draw().expect("a cursor") > began, "the view plays on");
    press(&mut h, STOP);
    assert_eq!((popped.draw(), playhead(&h)), (Some(began), began), "a stop shows where play began");
    popped.rest();
    assert!(!popped.wakes(|| h.run_steps(3)), "a timeline at rest wakes nobody");
}

/// Between two ticks of the hidden timeline the view goes on by the clock, at its own window's rate, and stops where
/// play does.
#[test]
fn the_view_goes_on_between_the_ticks_of_a_hidden_timeline() {
    let clock = ManualPlayClock::new();
    let (mut h, mut popped) = hidden(&clock);
    press(&mut h, PLAY);
    let from = playhead(&h);
    assert_eq!(popped.draw(), Some(from));
    for frame in 1..=6 {
        clock.step(FloatSecs::of(1.0 / 60.0));
        assert!(popped.waits.is_zero(), "frame {frame} asks for the next at once");
        let shows = popped.draw().expect("a cursor") - from;
        assert!((shows - frame * 1_000_000_000 / 60).abs() <= ROUND_NS, "frame {frame} shows {shows} ns on");
    }
    play_on(&mut h, &clock);
    assert!((popped.draw().expect("a cursor") - playhead(&h)).abs() <= ROUND_NS, "both stand at one time");

    // the end, which the timeline has not reached yet by its own ticks
    clock.step(FloatSecs::of(60.0));
    let end = popped.draw().expect("a cursor");
    popped.rest();
    h.run_steps(3);
    assert_eq!(playhead(&h), end, "the timeline ends where the view stopped");
    popped.rest();
    assert_eq!(popped.xy.cursor().map(|tick| tick.0), Some(end));
}

/// A lane's sound leads the playhead by the device's clock: the view goes by the same one between two ticks.
#[test]
fn the_view_goes_with_the_sound_of_a_hidden_timeline() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let ramps: Vec<i64> = (0..i64::from(RATE * SECONDS)).map(|k| k % 8_192).collect();
    let (commands, _) = opened_with(dir.path(), &ramps);
    let Growing { capture, x, y, pair } = growing(commands.captures().begin(1).expect("a run"));
    drop((x, y));
    capture.close().expect("closed");
    let shape = SoundShape {
        rate: NonZeroU32::new(DEVICE_RATE).expect("not 0"),
        channels: NonZeroU16::MIN,
    };
    let device = Arc::new(FakeAudioOut::new(shape, 0, HANG));
    let wall = ManualPlayClock::new();
    let mut panel = TimelinePanel::default();
    panel.set_sound_out(device.clone(), Arc::new(wall.clone()));
    let mut h = harness_of(commands.clone(), panel);
    h.state_mut().bar = true;
    settle(&mut h);
    put_playhead(&mut h);
    let mut popped = Popped::beside(&h, &commands, pair);
    h.state_mut().page = Page::Away;
    h.run_steps(3);

    assert!(popped.wakes(|| press(&mut h, PLAY)), "a play wakes the window");
    let heard = |callbacks: u32| {
        for _ in 0..callbacks {
            wall.step(FloatSecs::of(0.1));
            assert_eq!(device.play(CALLBACK_SAMPLES), CALLBACK_SAMPLES, "the clip is heard");
        }
    };
    // the playhead goes over from the wall to the sound heard within its first second
    for _ in 0..10 {
        heard(1);
        h.run_steps(1);
    }
    let from = popped.draw().expect("a cursor");
    assert!(popped.waits.is_zero(), "it asks for the next frame");
    heard(1);
    let shows = popped.draw().expect("a cursor");
    assert!((shows - from - 100_000_000).abs() <= ROUND_NS, "from {from} to {shows} without a tick");
    wall.step(FloatSecs::of(0.1));
    assert_eq!(popped.draw(), Some(shows), "a device that stalls holds the view too");
    h.run_steps(1);
    assert!(
        (playhead(&h) - shows).abs() <= ROUND_NS,
        "the timeline stands at {}, the view at {shows}",
        playhead(&h)
    );
}
