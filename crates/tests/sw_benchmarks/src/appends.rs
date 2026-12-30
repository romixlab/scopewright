//! `capture.append` to a track a script makes: far before the live end and at it, alone and beside a window that draws
//! the timeline as fast as it can.

use egui::vec2;
use egui_kittest::Harness;
use futures_lite::future::block_on;
use im_promise::{Runtime, Settings as PromiseSettings, Wake};
use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TrackRef};
use sw_capture_api::{Capture as _, MADE_VALUES_MAX, MadeItemOwned, MadeValueOwned, NewTrackOwned, NewTracksOwned, TrackKind};
use sw_commands::{Commands, Tick};
use sw_session_host::{Clock, SystemClock, Threads};
use sw_timeline_ui::TimelinePanel;
use ve_widget::Widget as _;
use ve_widget::context::Context;
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_quantity::parse_quantity;
use ww_si::units::Frame;
use ww_si::{AnyQuantityOwned, Count, Nanos};

/// How long the session ran before the track is made.
const BEGUN: Nanos<i64> = Nanos::new(643_000_000_000);
/// Calls of one row.
const CALLS: i64 = 60;
/// Time from one item to the next.
const EVERY: Nanos<i64> = Nanos::new(1_000);
/// The window.
const SIZE: [f32; 2] = [1_600.0, 900.0];

/// The host's clock on a session that has run for [BEGUN] already.
struct LateClock(SystemClock);

impl Clock for LateClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(self.0.now().raw() + BEGUN.get()))
    }

    fn wall_zero(&self) -> Tick {
        Tick(self.0.wall_zero().0 - BEGUN.get())
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        self.0.sleep_until(SessionTime::new(Nanos::new(at.raw() - BEGUN.get())))
    }
}

/// What one row measured.
struct Took {
    whole: Duration,
    /// The longest call.
    longest: Duration,
    frames: Count<Frame, u32>,
}

fn session() -> (Commands, Arc<LateClock>) {
    let clock = Arc::new(LateClock(SystemClock::new()));
    let actors = Actors::new("bench", Settings::default(), clock.now()).expect("the person joins");
    (Commands::new(Arc::new(actors), clock.clone(), Arc::new(Threads), [7; 16]), clock)
}

fn made(commands: &Commands) -> TrackRef {
    let short = |text: &str| MaxLen::new(text.to_owned()).expect("short");
    let track = NewTrackOwned {
        name: short("events"),
        kind: TrackKind::Points,
        unit: short("V"),
        sampled: None,
    };
    let tracks = NewTracksOwned { tape: None, tracks: MaxLen::new(vec![track]).expect("one") };
    let served = commands.clone().served();
    block_on(served.capture().create_tracks(&CallContext::local(), tracks)).expect("it is made")[0]
}

/// Appends [CALLS] full calls to `track`, the first item at `from`.
fn append(commands: &Commands, track: TrackRef, from: i64) -> (Duration, Duration) {
    let volt = parse_quantity("1.5 V", None).expect("a voltage");
    let volt = AnyQuantityOwned {
        prefix: volt.prefix.si().expect("a prefix"),
        value: volt.value,
        unit: volt.unit.to_si_expr().expect("a unit"),
    };
    let calls = i64::try_from(MADE_VALUES_MAX).expect("few");
    let served = commands.clone().served();
    let start = Instant::now();
    let mut longest = Duration::ZERO;
    for call in 0..CALLS {
        let item = |nth: i64| MadeItemOwned {
            at: SessionTime::new(Nanos::new(from + (call * calls + nth) * EVERY.get())),
            end: None,
            value: MadeValueOwned::Quantity(volt.clone()),
        };
        let items = MaxLen::new((0..calls).map(item).collect()).expect("a call's worth");
        let one = Instant::now();
        block_on(served.capture().append(&CallContext::local(), track, items)).expect("they go on");
        longest = longest.max(one.elapsed());
    }
    (start.elapsed(), longest)
}

struct Window {
    panel: TimelinePanel,
    cx: Context,
}

/// A window with the timeline of `commands`.
fn window(commands: Commands) -> Harness<'static, Window> {
    let (builder, render_state) = eventfull_headless::gpu_harness();
    let (runtime, calls) = Runtime::manual(Wake::None, PromiseSettings::default());
    let mut shared = Some((commands, runtime, render_state));
    let state = Window { panel: TimelinePanel::default(), cx: Context::new(Box::new(())) };
    builder.with_size(vec2(SIZE[0], SIZE[1])).build_ui_state(
        move |ui, window: &mut Window| {
            if let Some((commands, runtime, render_state)) = shared.take() {
                window.cx = sw_panels::context(commands, runtime, (ui.ctx().clone(), Some(render_state)));
                window.panel.init(&window.cx);
            }
            calls.settle();
            window.panel.logic(&window.cx);
            window.panel.ui(ui, &window.cx, egui::Id::unique("timeline"));
            calls.settle();
        },
        state,
    )
}

/// Where the first item of a row lies.
#[derive(Clone, Copy, PartialEq, Eq)]
enum From {
    /// At 0 s, far before the track was made.
    Zero,
    /// At the time of the call, the live end.
    Now,
}

/// One row: items on from `from`, beside a window that draws or not.
fn row(from: From, drawn: bool) -> Took {
    let (commands, clock) = session();
    let mut window = drawn.then(|| window(commands.clone()));
    let track = made(&commands);
    let from = match from {
        From::Zero => 0,
        From::Now => clock.now().raw(),
    };
    let done = Arc::new(AtomicBool::new(false));
    let appends = std::thread::spawn({
        let done = done.clone();
        move || {
            let took = append(&commands, track, from);
            done.store(true, Ordering::Release);
            took
        }
    });
    let mut frames = Count::new(0);
    while let Some(window) = window.as_mut().filter(|_| !done.load(Ordering::Acquire)) {
        window.step();
        frames += Count::new(1);
    }
    let (whole, longest) = appends.join().expect("the appends end");
    Took { whole, longest, frames }
}

/// The table of all rows.
pub(crate) fn run() -> String {
    let mut table = String::from("| Items at | Window | Events | Whole | Longest call | Frames |\n|---|---|---:|---:|---:|---:|\n");
    for drawn in [false, true] {
        for (from, place) in [(From::Zero, "0 s"), (From::Now, "now")] {
            let took = row(from, drawn);
            let events = CALLS * i64::try_from(MADE_VALUES_MAX).expect("few");
            let beside = if drawn { "draws" } else { "none" };
            writeln!(
                table,
                "| {place} | {beside} | {events} | {:.2?} | {:.2?} | {} |",
                took.whole, took.longest, took.frames
            )
            .expect("a String takes it");
        }
    }
    table
}
