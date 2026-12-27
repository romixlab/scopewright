//! A session with a meter that is followed live, and a window with a panel of lanes.

use egui::{Rect, Ui, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SessionTime, SourceRefOwned, TapeRun, TileNumber, TrackRef};
use sw_api::sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_layouts_api::{Layouts as _, PanelLaneOwned};
use sw_commands::{Commands, SettledTasks, Tick};
use sw_fake_device::FakeMeter;
use sw_lane_ui::{PanelLane, Shown};
use sw_live::{Feeder, LIVE_TRACKS_MAX, LiveItem, OwnValue};
use sw_live_testkit::{CURRENT, ROLE};
use sw_panels::{Home, LaneHost, LaneLooks, tile};
use sw_session_host::Clock;
use sw_tree::live::Change;
use sw_tree::typed::Value;
use sw_ui_testkit::Calls;
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ve_widget::context::Context;
use ve_widget::ve_frame::{SlotId, TileKey, note_drawn};
use wire_weaver::CallContext;
use wire_weaver::by_path::ByPath as _;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::prefix::Milli;
use ww_si::units::Ampere;
use ww_si::{Fixed, Millis, Nanos, Watt};

/// The tile the panel is in.
pub(crate) const TILE: TileNumber = TileNumber(3);
/// The name of the lane of the current.
pub(crate) const CURRENT_LANE: &str = "Current";
/// The time between two readings of the meter, in ticks.
pub(crate) const STEP: i64 = 1_000_000_000;
/// The value of the panel's own that [level] names.
const LEVEL: &str = "pin[0].level";
/// The value of the panel's own that [power] names.
const POWER: &str = "meter.power";
/// The size of a lane: its button group leaves the right half free.
const LANE: Vec2 = vec2(400.0, 60.0);
/// Frames after which a lane stands: the fonts are bound in the second, what a call answered shows in the next.
const FRAMES: usize = 4;

/// Longest a test waits for the recorder, which runs on threads of its own.
const WAIT_MAX: Duration = Duration::from_secs(60);
/// How often it looks again.
const LOOK_EVERY: Duration = Duration::from_millis(1);

/// A current as the tests name it: whole milliamperes.
type Current = Fixed<Ampere, Milli, i32>;

/// The session's clock, which only a test moves.
#[derive(Default)]
struct Moved(AtomicI64);

impl Clock for Moved {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(self.0.load(Ordering::SeqCst)))
    }

    fn wall_zero(&self) -> Tick {
        Tick(0)
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(core::future::pending())
    }
}

/// A session whose panels follow the current of a meter.
pub(crate) struct Stand {
    pub(crate) commands: Commands,
    clock: Arc<Moved>,
    tasks: Arc<SettledTasks>,
    feeder: Feeder,
    meter: Arc<FakeMeter>,
}

/// The current of the meter among the live values.
pub(crate) fn current() -> LiveItem {
    LiveItem { role: ROLE.to_owned(), name: CURRENT.to_owned() }
}

/// The level of a pin, which holds until the next one is read.
pub(crate) fn level() -> LiveItem {
    LiveItem { role: ROLE.to_owned(), name: LEVEL.to_owned() }
}

/// A power the panel computes, which holds while the link is up.
pub(crate) fn power() -> LiveItem {
    LiveItem { role: ROLE.to_owned(), name: POWER.to_owned() }
}

impl Stand {
    /// The meter is reached and has sent nothing yet.
    pub(crate) fn new() -> Self {
        let (clock, tasks) = (Arc::new(Moved::default()), Arc::new(SettledTasks::new()));
        let actors = Actors::new("ada", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock.clone(), tasks.clone(), [1; 16]);
        let mut feeder = commands.live().expect("a store in memory").follow(ROLE, Millis::new(100));
        let meter = Arc::new(FakeMeter::new());
        feeder.reached(&meter.api().expect("the fake describes itself"));
        commands.mount(ROLE, meter.clone()).expect("a role of its own");
        Self { commands, clock, tasks, feeder, meter }
    }

    /// The session's time.
    pub(crate) fn now(&self) -> Tick {
        Tick(self.commands.now().raw())
    }

    pub(crate) fn move_on(&self, by: i64) {
        self.clock.0.fetch_add(by, Ordering::SeqCst);
    }

    /// The meter measures `current` one [STEP] later.
    pub(crate) fn measure(&mut self, current: i32) {
        self.move_on(STEP);
        let value = Value::of(CURRENT, None, &Current::new(current)).expect("a number encodes");
        self.feeder.take(&Change::Value(value), self.now());
    }

    /// The panel follows as many values of its own as may be followed at once.
    pub(crate) fn fill(&mut self) {
        for number in 0..LIVE_TRACKS_MAX.get() {
            self.feeder.put(&format!("own[{number}]"), OwnValue::Level(true), self.now());
        }
    }

    /// The panel reads that the pin of [level] is high, one [STEP] later.
    pub(crate) fn read_high(&mut self) {
        self.move_on(STEP);
        self.feeder.put(LEVEL, OwnValue::Level(true), self.now());
    }

    /// The panel computes the power [power] from what the device tells after a change alone, one [STEP] later.
    pub(crate) fn compute_power(&mut self) {
        self.move_on(STEP);
        self.feeder.put(POWER, OwnValue::Power(Watt::base(5_u32)), self.now());
    }

    /// The panel draws on for `by` with the link up, and nothing comes.
    pub(crate) fn hold(&mut self, by: i64) {
        self.move_on(by);
        self.feeder.hold(self.now());
    }

    /// The link to the meter goes down.
    pub(crate) fn lose(&mut self) {
        self.feeder.take(&Change::Disconnected, self.now());
    }

    /// Eight readings, one each [STEP].
    pub(crate) fn measure_eight(&mut self) {
        for current in 1..=8 {
            self.measure(current * 100);
        }
    }

    /// [Self::measure_eight] while the session records the meter; the recorded track.
    pub(crate) fn record_eight(&mut self) -> TrackRef {
        let source = SourceRefOwned {
            role: RoleOwned(MaxLen::new(ROLE.to_owned()).expect("a short role")),
            path: MaxLen::new(CURRENT.to_owned()).expect("a short path"),
        };
        let spec = RecordSpecOwned {
            sources: Some(MaxLen::new(vec![source]).expect("one source")),
            onto: RecordOntoOwned::Gathering,
        };
        let served = self.commands.clone().served();
        let at = block_on(served.capture().record(&CallContext::local(), spec)).expect("the meter records").at();
        for current in 1..=8 {
            self.measure(current * 100);
            self.meter.rails()[0].set_current(Current::new(current * 100));
            self.recorded(at);
        }
        self.recorded(at)
    }

    /// Waits until the run `at` holds a value of this moment; its track.
    fn recorded(&self, at: TapeRun) -> TrackRef {
        let (start, now) = (Instant::now(), self.now());
        loop {
            let captures = self.commands.captures();
            let store = captures.store();
            let snapshot = store.snapshot().expect("the store reads");
            let tracks = snapshot.runs.get(&at.run).into_iter().flat_map(|run| &run.tracks);
            for (id, track) in tracks {
                let read = track.items(None, store.cache()).expect("the track reads");
                if read.items.iter().any(|item| item.start == now.0) {
                    return TrackRef { run: at.run, track: *id };
                }
            }
            assert!(start.elapsed() < WAIT_MAX, "the recorder wrote nothing at {now:?}");
            std::thread::sleep(LOOK_EVERY);
        }
    }

    /// What the commands list of the open panels' lanes.
    pub(crate) fn listed(&self) -> Vec<PanelLaneOwned> {
        let served = self.commands.clone().served();
        let listed = block_on(served.layouts().panel_lanes(&CallContext::local()));
        listed.expect("readable").into_inner()
    }
}

/// How the window of a test draws.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gpu {
    Wgpu,
    Without,
}

/// A lane a test has in its panel.
pub(crate) struct Wanted {
    pub(crate) name: &'static str,
    pub(crate) item: LiveItem,
    pub(crate) field: Option<&'static str>,
    pub(crate) refused: Option<&'static str>,
}

impl Wanted {
    pub(crate) fn current() -> Self {
        Self { name: CURRENT_LANE, item: current(), field: None, refused: None }
    }
}

/// The window's panels, each with the lane [Self::lane].
pub(crate) struct Panels {
    /// One for each panel; the first is made in the first frame.
    pub(crate) hosts: Vec<LaneHost>,
    pub(crate) lane: Wanted,
    /// The person has another tab in front.
    pub(crate) is_hidden: bool,
    /// What each panel's lane showed in the last frame.
    pub(crate) shown: Vec<Shown>,
    /// Kept as the app keeps it for the widgets.
    cx: Context,
}

impl Panels {
    pub(crate) fn host(&self) -> &LaneHost {
        self.hosts.first().expect("the first frame made the panel")
    }

    /// What the first panel's lane shows.
    pub(crate) fn first(&self) -> &Shown {
        self.shown.first().expect("the panel was drawn")
    }
}

/// A window with a panel of the lane `lane`, whose looks came with the layout, before its first frame is over.
pub(crate) fn opened(stand: &Stand, lane: Wanted, looks: LaneLooks, gpu: Gpu) -> Harness<'static, Panels> {
    let (builder, render_state) = eventfull_headless::gpu_harness();
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let (calls, tasks) = (Calls::new(manual), Arc::clone(&stand.tasks));
    let render_state = Some(render_state).filter(|_| gpu == Gpu::Wgpu);
    // made in the first frame: the widgets' context holds the egui context that draws them, as in the app
    let mut shared = Some((stand.commands.clone(), runtime, render_state, looks));
    let draw = move |ui: &mut Ui, panels: &mut Panels| {
        if let Some((commands, runtime, render_state, looks)) = shared.take() {
            panels.cx = sw_panels::context(commands.clone(), runtime, (ui.ctx().clone(), render_state));
            panels.hosts.push(LaneHost::new(commands, Home::of(&panels.cx), looks));
        }
        calls.settle();
        show(ui, panels);
        calls.settle_with(&tasks);
    };
    let panels = Panels {
        hosts: Vec::new(),
        lane,
        is_hidden: false,
        shown: Vec::new(),
        cx: Context::new(Box::new(())),
    };
    builder.with_size(vec2(480.0, 320.0)).build_ui_state(draw, panels)
}

/// [opened] with the lane of the current as nobody changed it, drawn until it stands.
pub(crate) fn window(stand: &Stand) -> Harness<'static, Panels> {
    let mut h = opened(stand, Wanted::current(), LaneLooks::default(), Gpu::Wgpu);
    settle(&mut h);
    h
}

fn show(ui: &mut Ui, panels: &mut Panels) {
    panels.shown.clear();
    if panels.is_hidden {
        return;
    }
    let tile = TileKey { desk: 1, slot: SlotId(0) };
    note_drawn(ui.ctx(), tile);
    tile::give_numbers(ui.ctx(), [(tile, TILE)]);
    let lane = &panels.lane;
    for (at, host) in panels.hosts.iter().enumerate() {
        let shown = ui.push_id(at, |ui| {
            let mut drawn = PanelLane::new(lane.name, &lane.item).size(LANE).refused(lane.refused);
            if let Some(field) = lane.field {
                drawn = drawn.field(field);
            }
            drawn.show(ui, host)
        });
        panels.shown.push(shown.inner);
    }
}

pub(crate) fn settle(h: &mut Harness<'static, Panels>) {
    h.run_steps(FRAMES);
}

/// What the lane says to accessibility.
pub(crate) fn said(h: &Harness<'static, Panels>) -> String {
    let lane = h.get_by_label(h.state().lane.name);
    lane.accesskit_node().value().unwrap_or_default()
}

/// Where the lane is.
pub(crate) fn rect(h: &Harness<'static, Panels>) -> Rect {
    h.get_by_label(h.state().lane.name).rect()
}
