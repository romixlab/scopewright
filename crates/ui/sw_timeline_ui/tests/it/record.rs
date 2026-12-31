//! A recording of a fake Portwright's streams draws on a lane each while it runs.

use crate::session::TestSession;
use crate::{HELD_AT_NS, PERSON, SteppingClock, harness_stepped, settle};
use egui_kittest::kittest::Queryable as _;
use std::future::Future;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api_types::{RoleOwned, RunId, SourceRefOwned, TrackId};
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_commands::Commands;
use sw_fake_device::{FakePortwright, PortState};
use sw_session_host::{Clock as _, Tasks};
use sw_timeline_ui::TimelinePanel;
use tokio::runtime::{Builder, Handle, Runtime};
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::Fixed;

/// The streams recorded, in the order of their lanes.
const PATHS: [&str; 3] = ["plug.current", "plug.port", "console[0].received"];
/// How often the test lets the recorder run before it gives up on an item.
const TURNS_MAX: usize = 1_000;
/// Between two samples of the current.
const SAMPLE_NS: i64 = 100_000_000;
/// A window with room for every lane of a recording.
const TALL: [f32; 2] = [900.0, 640.0];

/// Background work that goes on only while the test waits.
struct OnTest {
    runtime: Handle,
    /// The name of the work that cannot start, as on a host out of threads.
    refused: Arc<Mutex<Option<&'static str>>>,
}

impl Tasks for OnTest {
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        if *self.refused.lock().expect("no test panics holding it") == Some(name) {
            return Err(std::io::ErrorKind::WouldBlock.into());
        }
        self.runtime.spawn(work);
        Ok(())
    }
    fn blocking(&self, _name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        // run at once: the test decides the order
        work();
        Ok(())
    }
}

/// A session that records a fake Portwright under `pw0`, on a clock the test sets.
pub(crate) struct Bench {
    runtime: Runtime,
    pub(crate) clock: Arc<SteppingClock>,
    /// The session, its background work run by the test on [Self::run]: the harness waits for none of it.
    pub(crate) commands: TestSession,
    pub(crate) device: Arc<FakePortwright>,
    /// Where pw0 is mounted.
    pub(crate) index: u32,
    refused: Arc<Mutex<Option<&'static str>>>,
}

impl Bench {
    pub(crate) fn new() -> Self {
        Self::on(SteppingClock::new(0))
    }

    /// [Self::new] on a session whose time 0 stands at `wall_zero_ns` after the Unix epoch.
    pub(crate) fn dated(wall_zero_ns: i64) -> Self {
        Self::on(SteppingClock::on_wall(0, wall_zero_ns))
    }

    fn on(clock: SteppingClock) -> Self {
        let runtime = Builder::new_current_thread().build().expect("a runtime");
        let clock = Arc::new(clock);
        let actors = Actors::new(PERSON, Settings::default(), clock.now()).expect("the person joins");
        let refused = Arc::<Mutex<Option<&str>>>::default();
        let tasks = Arc::new(OnTest { runtime: runtime.handle().clone(), refused: refused.clone() });
        let commands = TestSession::driven(Commands::new(Arc::new(actors), clock.clone(), tasks, [7; 16]));
        let device = Arc::new(FakePortwright::new());
        let index = commands.mount("pw0", device.clone()).expect("pw0 is a role");
        Self { runtime, clock, commands, device, index, refused }
    }

    /// Lets no background work called `name` start from now on.
    pub(crate) fn refuse(&self, name: &'static str) {
        *self.refused.lock().expect("no test panics holding it") = Some(name);
    }

    pub(crate) fn run<T>(&self, work: impl Future<Output = T>) -> T {
        self.runtime.block_on(work)
    }

    /// Records the streams of pw0 at `paths` from now on, on a run it answers.
    pub(crate) fn record(&self, paths: &[&str]) -> RunId {
        let source = |path: &str| SourceRefOwned {
            role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
            path: MaxLen::new(path.to_owned()).expect("short"),
        };
        let sources = MaxLen::new(paths.iter().copied().map(source).collect()).expect("few sources");
        let spec = RecordSpecOwned { sources: Some(sources), onto: RecordOntoOwned::Gathering };
        let served = self.commands.clone().served();
        self.run(async { served.capture().record(&CallContext::local(), spec).await }).expect("a run").run
    }

    /// The tracks of the run `tape`, in the order of the paths recorded, and how many items they hold together.
    pub(crate) fn tracks(&self, tape: RunId) -> (Vec<TrackId>, usize) {
        let captures = self.commands.captures();
        let store = captures.store();
        let snapshot = store.snapshot().expect("the store is readable");
        let run = snapshot.runs.get(&tape).expect("the tape is written");
        let items = run
            .tracks
            .values()
            .map(|track| track.items(None, store.cache()).expect("the track reads").items.len());
        (run.tracks.keys().copied().collect(), items.sum())
    }

    /// At `at_ns` of session time, what `feed` makes the device send is on the run `tape`.
    pub(crate) fn send(&self, tape: RunId, at_ns: i64, feed: impl FnOnce(&FakePortwright)) {
        let before = self.tracks(tape).1;
        self.clock.now_ns.store(at_ns, Ordering::SeqCst);
        feed(&self.device);
        for _ in 0..TURNS_MAX {
            if self.tracks(tape).1 > before {
                return;
            }
            self.run(tokio::task::yield_now());
        }
        panic!("nothing was recorded at {at_ns} ns");
    }

    /// Two seconds of a device that attaches and draws current: the port, the current and what the UART says.
    fn power_up(&self, tape: RunId, from_ns: i64) {
        self.send(tape, from_ns, |pw0| pw0.plug().bring(PortState::Attached { contract: Fixed::new(5_000) }));
        for (nth, milliamps) in [80, 250, 900, 1_400, 1_250, 600, 620, 610, 600, 605].into_iter().enumerate() {
            let at = i64::try_from(nth).expect("few samples") * SAMPLE_NS;
            self.send(tape, from_ns + 1 + at, |pw0| pw0.plug().measure(Fixed::new(milliamps)));
        }
        self.send(tape, from_ns + 10 * SAMPLE_NS, |pw0| pw0.consoles()[0].receive("boot"));
        self.send(tape, from_ns + 15 * SAMPLE_NS, |pw0| {
            pw0.plug().bring(PortState::Attached { contract: Fixed::new(9_000) })
        });
        self.send(tape, from_ns + 20 * SAMPLE_NS, |pw0| pw0.consoles()[0].receive("ready"));
    }
}

/// The panel is open before anything records: the lanes come with the recording and fill as it goes on.
#[test]
fn a_recording_draws_on_a_lane_per_stream_while_it_runs() {
    let bench = Bench::new();
    let mut h = harness_stepped(bench.commands.clone(), TimelinePanel::default(), (TALL, 1.0 / 60.0));
    settle(&mut h);
    assert!(h.state().panel.is_empty(), "nothing records yet");
    h.get_by_label(sw_timeline_ui::EMPTY_TITLE);
    h.snapshot_options("empty", &sw_ui_testkit::snapshot_options());
    let tape = bench.record(&PATHS);
    let (tracks, _) = bench.tracks(tape);
    assert_eq!(tracks.len(), PATHS.len(), "a track per stream");
    settle(&mut h);
    assert!(h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_none(), "the lanes take the room");
    for track in &tracks {
        assert!(h.state().panel.lane_rect(*track).is_some(), "the lane of {track:?} is there before its first item");
    }
    bench.power_up(tape, 1_000_000_000);
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    h.snapshot_options("recording", &sw_ui_testkit::snapshot_options());
}

/// A window with room for the lanes that the state of the port splits into, too.
const TALLER: [f32; 2] = [900.0, 1_400.0];

/// The part of a lane's length, from 0 to 1, that `at_ns` lies at in the window.
fn share_at(h: &egui_kittest::Harness<'_, crate::State>, bench: &Bench, at_ns: i64) -> f32 {
    let window = h.state().panel.window().expect("the view is drawn");
    let shown = window.visible(bench.commands.captures().clock()).expect("in the clock's range");
    let (from, to) = (shown.start().0, shown.end().0);
    ((at_ns - from) as f64 / (to - from) as f64) as f32
}

/// The recorder says nothing of how far it wrote a track without a new item: the last value holds to the session's time, as on
/// the track's own lane, and not to the end of the window.
#[test]
fn a_lane_split_off_a_track_shows_no_value_past_the_end_of_what_is_recorded() {
    let bench = Bench::new();
    let mut h = harness_stepped(bench.commands.clone(), TimelinePanel::default(), (TALLER, 1.0 / 60.0));
    let tape = bench.record(&["plug.port"]);
    bench.send(tape, 1_000_000_000, |pw0| {
        pw0.plug().bring(PortState::Attached { contract: Fixed::new(5_000) })
    });
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    settle(&mut h);
    let end = share_at(&h, &bench, HELD_AT_NS);
    assert!(end < 0.9, "the window goes on past the recording: it ends at {end}");
    let lane = h.get_by_label_contains(": Attached").rect();
    let image = h.render().expect("the window renders");
    // what a column shows in the middle of the lane, and above its bands
    let is_painted = |share: f32| {
        let x = (lane.left() + share * lane.width()) as u32;
        image.get_pixel(x, lane.center().y as u32) != image.get_pixel(x, lane.top() as u32 + 1)
    };
    let spread = |from: f32, to: f32| (1_u8..20).map(move |nth| from + (to - from) * f32::from(nth) / 20.0);
    assert!(spread(end - 0.1, end).all(is_painted), "the value holds to the end of the recording");
    let past = spread(end, 1.0).filter(|share| is_painted(*share)).count();
    assert_eq!(past, 0, "places past the end that show a value");
}
