//! The Meter panel: it shows what the dongle measures and asks it for what the person clicks.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use portwright_api::{Ampere, MeterReading, Volt};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use sw_actors::{Actors, Settings};
use sw_api::sw_api_types::SessionTime;
use sw_commands::{Commands, Tick};
use sw_live::LiveItem;
use sw_mock_portwright::MockPortwright;
use sw_panel_testkit::{Bench, Opened, ROLE, shows, snapshot_options, texts, until};
use sw_panels::RoleWidget;
use sw_portwright::meter::Meter;
use sw_session_host::{Clock, Threads};
use sw_tree::{Change, Device, Live, live};
use wire_weaver::call::{BoxFuture, ItemStream};
use wire_weaver::observe::ObserveMode;
use ww_si::{Micros, Millis, Nanos};

/// What a lane says before its first value.
const UNREAD: &str = "Not read from the device yet";

/// The Meter panel whose lanes show the last 2 minutes, as a layout saves it.
const LONG: &str = r#"{
    "panel_kind": "portwright-meter",
    "place": { "role": "portwright0", "path": "meter" },
    "lanes": { "current": { "span_ms": 120000 }, "VBUS in": { "span_ms": 120000 }, "power": { "span_ms": 120000 } }
}"#;

/// Where the session's clock starts, in nanoseconds: later than the dongle's own, which starts at zero.
const START: i64 = 1_000_000_000_000;

/// A session clock that moves only when a test moves it.
struct TestClock(AtomicI64);

impl TestClock {
    fn advance(&self, by: Millis<u32>) {
        self.0.fetch_add(i64::from(by.get()) * 1_000_000, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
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

/// A session with a dongle that measures 0.3 A at 5 V, on a clock the test moves.
struct Timed {
    bench: Bench,
    clock: Arc<TestClock>,
}

impl Timed {
    fn start() -> Self {
        // later than the dongle's own clock, which starts at zero
        let clock = Arc::new(TestClock(AtomicI64::new(START)));
        let actors = Actors::new("tester", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock.clone(), Arc::new(Threads), [1; 16]);
        let mock = dongle(0.3);
        commands.mount(ROLE, mock.api()).expect("the role is free");
        Self { bench: Bench { commands, mock }, clock }
    }

    /// The dongle measures `amps` 100 ms later, and the lane of the current has it.
    fn measure(&self, h: &mut Harness<'_, Opened>, amps: f32) {
        self.clock.advance(Millis::new(100));
        measure(&self.bench, amps);
        until(h, "the reading on the lane", |h| {
            newest(h, "current").is_some_and(|newest| near(newest, amps.into()))
        });
    }

    /// The times of the live value `name` on the session's clock.
    fn times(&self, name: &str) -> Vec<i64> {
        let live = self.bench.commands.live().expect("the live values are kept");
        let lane = live.track(&item(name)).expect("the value has a track");
        let store = live.captures().store();
        let run = lane.run.expect("the track is in a run");
        let snapshot = store.snapshot().expect("the store reads");
        let track = snapshot.runs.get(&run).and_then(|run| run.tracks.get(&lane.track)).expect("the track is there");
        let read = track.items(None, store.cache()).expect("the track reads");
        read.items.iter().map(|item| item.start).collect()
    }

    /// When each gap of the live value `name` ended, in milliseconds after the first reading.
    fn gap_ends(&self, name: &str) -> Vec<i64> {
        let live = self.bench.commands.live().expect("the live values are kept");
        let lane = live.track(&item(name)).expect("the value has a track");
        let run = lane.run.expect("the track is in a run");
        let gaps = live.captures().store().gaps(run, lane.track);
        gaps.iter().map(|gap| (gap.end().0 - START) / 1_000_000).collect()
    }
}

fn item(name: &str) -> LiveItem {
    LiveItem { role: ROLE.to_owned(), name: name.to_owned() }
}

/// A dongle just started, which measures `amps` at 5 V.
fn dongle(amps: f32) -> MockPortwright {
    let mock = MockPortwright::start();
    mock.with(move |state| state.reading = reading(amps));
    mock
}

fn reading(amps: f32) -> MeterReading {
    MeterReading { vbus_in: Volt::base(5.0), current: Ampere::base(amps) }
}

/// What the lane `name` says to accessibility; the value before it in the row has the same name.
fn lane(h: &Harness<'_, Opened>, name: &str) -> Option<String> {
    let mut said = texts(h)
        .into_iter()
        .filter_map(|line| line.strip_prefix(name)?.strip_prefix(": ").map(str::to_owned));
    said.find(|said| said.contains(" to ") || said.contains(UNREAD))
}

/// The newest value the lane `name` says, in its unit without a prefix.
fn newest(h: &Harness<'_, Opened>, name: &str) -> Option<f64> {
    let said = lane(h, name)?;
    let (number, unit) = said.split_once(", ")?.0.split_once(' ')?;
    base(number, unit)
}

/// The lowest and the highest value the lane `name` says, as [newest].
fn extremes(h: &Harness<'_, Opened>, name: &str) -> Option<(f64, f64)> {
    let said = lane(h, name)?;
    let (lowest, highest) = said.rsplit_once(", ")?.1.split_once(" to ")?;
    let (highest, unit) = highest.split_once(' ')?;
    base(lowest, unit).zip(base(highest, unit))
}

/// `number` of `unit`, such as `mA`, in the unit without its prefix.
fn base(number: &str, unit: &str) -> Option<f64> {
    let number: f64 = number.replace('\u{2212}', "-").parse().ok()?;
    Some(if unit.starts_with('m') { number / 1_000.0 } else { number })
}

/// Whether two values are the same as a lane writes them, with three digits.
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.006 * b.abs().max(0.01)
}

/// Whether the lane `name` shows values from `lowest` to `highest`.
fn spans(h: &Harness<'_, Opened>, name: &str, (lowest, highest): (f64, f64)) -> bool {
    extremes(h, name).is_some_and(|(low, high)| near(low, lowest) && near(high, highest))
}

fn open(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.open("portwright-meter", "meter", vec2(420.0, 500.0));
    until(&mut h, "the averaging window", |h| shows(h, "Averaging window: 10.0 ms"));
    h
}

/// The panel with lanes of 2 minutes, once its first reading is on them.
fn open_long(bench: &Bench) -> Harness<'static, Opened> {
    let widget: RoleWidget = serde_json::from_str(LONG).expect("a layout's panel");
    let mut h = bench.show(Box::new(widget), vec2(420.0, 500.0));
    until(&mut h, "the first reading", |h| spans(h, "current", (0.3, 0.3)) && spans(h, "power", (1.5, 1.5)));
    h
}

/// The dongle measures `amps` at 5 V from now on.
fn measure(bench: &Bench, amps: f32) {
    bench.mock.with(move |state| state.reading = reading(amps));
    bench.mock.advance(Millis::new(100));
}

#[test]
fn it_follows_what_the_dongle_measures() {
    let timed = Timed::start();
    let mut h = open(&timed.bench);
    // 2 s to the device, then 2 s back; no two readings are alike, so each is waited for
    for step in 0..20_u8 {
        timed.measure(&mut h, 0.12 + f32::from(step) / 1_000.0);
    }
    assert!(shows(&h, "current: 139"));
    assert!(shows(&h, "The computer feeds the device."));
    for step in 0..20_u8 {
        timed.measure(&mut h, -0.25 - f32::from(step) / 500.0);
    }
    assert!(shows(&h, "The device feeds the computer."));
    h.snapshot_options("meter", &snapshot_options());
}

/// P2482#27dec-0011b: the charts started again with each new observation and each start of the dongle.
#[test]
fn the_lanes_go_on_over_a_new_observation_and_a_restart_of_the_dongle() {
    let timed = Timed::start();
    let bench = &timed.bench;
    let mut h = open_long(bench);
    timed.measure(&mut h, 0.9);
    timed.measure(&mut h, 0.4);
    assert!(spans(&h, "current", (0.3, 0.9)), "{:?}", lane(&h, "current"));

    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    timed.clock.advance(Millis::new(2_000));
    bench.plug();
    until(&mut h, "the dongle to be back", |h| !shows(h, "Not connected."));
    timed.measure(&mut h, 0.5);
    assert!(spans(&h, "current", (0.3, 0.9)), "a new observation: {:?}", lane(&h, "current"));
    assert_eq!(timed.gap_ends("meter.reading"), [2_200]);

    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    timed.clock.advance(Millis::new(2_000));
    let restarted = dongle(0.6);
    bench.commands.mount(ROLE, restarted.api()).expect("the role is known");
    until(&mut h, "the first reading of the restarted dongle", |h| {
        newest(h, "current").is_some_and(|amps| near(amps, 0.6))
    });
    assert!(spans(&h, "current", (0.3, 0.9)), "a restart: {:?}", lane(&h, "current"));
    assert!(spans(&h, "power", (1.5, 4.5)), "the panel's own power too: {:?}", lane(&h, "power"));
    let back = [2_200, 4_300];
    assert_eq!(timed.gap_ends("meter.reading"), back, "nothing was measured while the dongle was away");
    assert_eq!(timed.gap_ends("meter.power"), back, "a dongle that restarts early tells earlier times");
}

/// P2482#27dec-0011b: the charts showed zero before the first reading.
#[test]
fn nothing_stands_on_a_lane_before_the_first_reading() {
    let timed = Timed::start();
    timed.bench.unplug();
    let mut h = timed.bench.open("portwright-meter", "meter", vec2(420.0, 500.0));
    until(&mut h, "the panel without a dongle", |h| shows(h, "Not connected."));
    for name in ["current", "VBUS in", "power"] {
        assert!(lane(&h, name).is_some_and(|said| said.contains(UNREAD)), "{name}: {:?}", lane(&h, name));
        assert_eq!(extremes(&h, name), None, "{name} has no lowest and highest value");
    }
    assert!(shows(&h, "Nothing is measured yet."));

    timed.bench.plug();
    until(&mut h, "the first reading", |h| spans(h, "current", (0.3, 0.3)));
    assert!(spans(&h, "VBUS in", (5.0, 5.0)), "no zero was measured: {:?}", lane(&h, "VBUS in"));
    until(&mut h, "the first power", |h| spans(h, "power", (1.5, 1.5)));
}

/// P2482#27dec-0011b: a current that flowed back was drawn by its size.
#[test]
fn what_flows_back_is_under_zero() {
    let timed = Timed::start();
    let mut h = open_long(&timed.bench);
    timed.measure(&mut h, -0.12);
    assert!(spans(&h, "current", (-0.12, 0.3)), "{:?}", lane(&h, "current"));
    until(&mut h, "the power", |h| newest(h, "power").is_some_and(|watts| near(watts, -0.6)));
    assert!(spans(&h, "power", (-0.6, 1.5)), "{:?}", lane(&h, "power"));
}

#[test]
fn each_reading_has_one_power_at_its_time() {
    let timed = Timed::start();
    let mut h = open_long(&timed.bench);
    for amps in [0.1, 0.2, -0.3, 0.4] {
        timed.measure(&mut h, amps);
    }
    let powers = timed.times("meter.power");
    assert!(powers.len() >= 5, "the first reading and four more: {powers:?}");
    assert_eq!(powers, timed.times("meter.reading"));
}

#[test]
fn next_to_no_current_moves_nothing_below_it() {
    let timed = Timed::start();
    let mut h = open(&timed.bench);
    let below = |h: &Harness<'_, Opened>| h.get_by_label("Reset").rect().top();
    until(&mut h, "the first reading", |h| shows(h, "The computer feeds the device."));
    let before = below(&h);
    measure(&timed.bench, 0.004);
    until(&mut h, "the noise", |h| shows(h, "Next to no current: noise."));
    assert_eq!(below(&h), before);
}

#[test]
fn reset_starts_the_totals_anew() {
    let bench = Bench::start();
    bench.mock.with(|state| state.totals.charge = ww_si::Coulomb::base(3.6));
    let mut h = open(&bench);
    until(&mut h, "the charge", |h| shows(h, "charge: 1.00 mAh"));
    h.get_by_label("Reset").click();
    until(&mut h, "the question in view", |h| {
        h.query_by_label("Send it").is_some_and(|send| send.rect().bottom() <= 500.0)
    });
    h.get_by_label("Send it").click();
    until(&mut h, "the answer", |h| shows(h, "The totals start at zero."));
    // the dongle sends a change of the totals once its clock has moved on
    bench.mock.advance(Millis::new(100));
    until(&mut h, "no charge", |h| shows(h, "charge: 0.00 mAh"));
}

#[test]
fn it_keeps_the_last_values_of_a_dongle_that_left() {
    let bench = Bench::start();
    let mut h = open(&bench);
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "Averaging window: 10.0 ms"));
    bench.plug();
    until(&mut h, "the dongle to be back", |h| !shows(h, "Not connected."));
}

/// What reaches the panel while others come and go who want every sample of the meter, as a recording and the level of
/// its input do: the model never starts anew, and tells the powers for the lane in order.
#[test]
fn the_readings_go_on_while_others_follow_every_sample() {
    let bench = Bench::start();
    let device = block_on(Device::reach(bench.commands.caller(), ROLE.to_owned()))
        .expect("reads")
        .expect("connected");
    let mut changes: ItemStream<Change> = Box::pin(live::changes::<Meter>(device.clone()).map(Ok));
    let (mut live, mut starts, mut last, mut back) = (Live::<Meter>::default(), 0, 0.0, Vec::new());
    let mut other = None;
    for step in 1..=100_u8 {
        // the other comes, stays for half a second and goes, eight times
        other = match step % 12 {
            0 => {
                let every = ObserveMode::Samples { every: Micros::new(0), max_age: Micros::new(100_000) };
                Some(block_on(device.follow("meter", &["reading"], every)).expect("the meter gives samples"))
            }
            5 => None,
            _ => other,
        };
        let amps = f32::from(step) / 100.0;
        measure(&bench, amps);
        while live.model.reading.as_ref().is_none_or(|reading| reading.current != Ampere::base(amps)) {
            let change = bench.mock.next(&mut changes);
            match &change {
                Change::Up => starts += 1,
                Change::Value(value) if value.name == "meter.reading" => {
                    let at = value.at.expect("the dongle says when").to_f64();
                    if at < last {
                        back.push((step, last - at));
                    }
                    last = at;
                }
                _ => {}
            }
            live.take(change);
        }
    }
    drop(other);
    let powers: Vec<_> = live.model.powers_after(None).map(|(taken, power)| (taken.at.to_f64(), power.to_f64())).collect();
    let told = format!("{starts} starts, steps back in time (step, seconds): {back:?}, powers: {powers:?}");
    assert_eq!(starts, 1, "{told}");
    assert!(powers.is_sorted_by_key(|(at, _)| *at), "{told}");
    // 1 A at 5 V at the end
    assert!(powers.last().is_some_and(|(_, watts)| (watts - 5.0).abs() < 1e-3), "{told}");
}
