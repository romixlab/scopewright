//! What the open panels and the farm follow of a dongle, on the live tracks that small lanes draw: each value once, a
//! gap where nothing was followed, and nothing of it in a saved project.

use egui::{Vec2, vec2};
use egui_kittest::Harness;
use futures_lite::future::block_on;
use portwright_api::{Ampere, MeterReading, Volt};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SessionTime};
use sw_api::sw_session_api::{Project as _, ProjectPathOwned, Session as _};
use sw_commands::{Commands, Limits, Tick};
use sw_devices::FakeHub;
use sw_live::{Live, LiveItem};
use sw_mock_portwright::MockPortwright;
use sw_panel_testkit::{Bench, Opened, ROLE, shows, until};
use sw_portwright_ui::farm::FarmWidget;
use sw_session_host::{Clock, Threads};
use wire_weaver::CallContext;
use wire_weaver::by_path::decode;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::prefix::Milli;
use ww_si::units::{Ampere as AmpereUnit, Item};
use ww_si::{Count, Fixed, Millis, Nanos};

/// The time between two measurements, on the clocks of the session and of the dongle: more than the shortest between
/// two values of a panel, less than the longest.
const STEP: Millis<u32> = Millis::new(100);
/// The size of a panel's window.
const PANEL: Vec2 = Vec2::new(420.0, 700.0);

/// A current as the tests name it: whole milliamperes.
type Current = Fixed<AmpereUnit, Milli, i32>;

/// The session's clock, which only a test moves.
#[derive(Default)]
struct Moved(AtomicI64);

impl Moved {
    fn move_on(&self, by: Millis<u32>) {
        self.0.fetch_add(i64::from(by.get()) * 1_000_000, Ordering::SeqCst);
    }
}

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

/// A dongle in a session, both on clocks the test moves.
struct Stand {
    bench: Bench,
    clock: Arc<Moved>,
}

/// What is on the live track of the meter.
#[derive(Debug)]
struct Track {
    currents: Vec<Current>,
    gaps: Count<Item, u32>,
}

impl Stand {
    /// The dongle mounted under [ROLE], in a session without files.
    fn mounted() -> Self {
        let stand = Self::on(|actors, clock| Commands::new(actors, clock, Arc::new(Threads), [1; 16]));
        stand.bench.plug();
        stand
    }

    /// As [Self::mounted], its project on files below `folder`.
    fn on_files(folder: &Path) -> Self {
        let folders = sw_paths::Folders::under(folder.to_owned());
        let stand = Self::on(|actors, clock| {
            Commands::on_files(actors, clock, Arc::new(Threads), folders, [1; 16], Limits::default()).expect("an untitled project")
        });
        stand.bench.plug();
        stand
    }

    /// The dongle on a hub, connected under [ROLE], as the farm lists it.
    fn on_a_hub() -> Self {
        let stand = Self::on(|actors, clock| Commands::new(actors, clock, Arc::new(Threads), [1; 16]));
        let hub = Arc::new(FakeHub::new());
        let commands = &stand.bench.commands;
        commands.use_hub(hub.clone());
        let key = hub.plug("portwright", "A000", stand.bench.mock.api());
        let (api, cx) = (commands.caller(), CallContext::local());
        let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("a short role"));
        block_on(async {
            let devices = api.hub().devices(&cx).await.expect("the hub lists its devices").into_inner();
            let device = devices.into_iter().find(|device| device.key.0.as_str() == key).expect("it is plugged in");
            api.hub().bind(&cx, role.clone(), device.key).await.expect("the role is free");
            api.hub().connect(&cx, role).await.expect("the hub has the device");
        });
        stand
    }

    fn on(make: impl FnOnce(Arc<Actors>, Arc<Moved>) -> Commands) -> Self {
        let clock = Arc::new(Moved::default());
        let actors = Actors::new("tester", Settings::default(), clock.now()).expect("the person joins");
        let commands = make(Arc::new(actors), clock.clone());
        let bench = Bench { commands, mock: MockPortwright::start() };
        Self { bench, clock }
    }

    /// The panel `kind` of the dongle, once it shows the current.
    fn open(&self, kind: &str) -> Harness<'static, Opened> {
        let mut h = self.bench.open(kind, "", PANEL);
        until(&mut h, "a current", |h| shows(h, "current: 0.0"));
        h
    }

    /// The dongle measures `current` at 5 V, one [STEP] after what it measured before.
    fn measure(&self, current: Current) {
        self.clock.move_on(STEP);
        self.bench.mock.with(move |state| {
            state.reading = MeterReading { vbus_in: Volt::base(5.0), current: Ampere::milli(current.get()) };
        });
        self.bench.mock.advance(STEP);
    }

    /// Measures each of `currents` and waits until the panel `h` shows it.
    fn follow(&self, h: &mut Harness<'static, Opened>, currents: &[Current]) {
        for &current in currents {
            self.measure(current);
            until(h, "the current", |h| shows(h, &amps(current)));
        }
    }

    /// The live values of the project that is shown.
    fn live(&self) -> Live {
        self.bench.commands.live().expect("a store in memory")
    }

    /// The live track of the meter in the project that is shown; empty while there is none.
    fn track(&self) -> Track {
        let live = self.live();
        let Some(lane) = live.track(&reading()) else {
            return Track { currents: Vec::new(), gaps: Count::new(0) };
        };
        let (store, run) = (live.captures().store(), lane.run.expect("a live track names its run"));
        let snapshot = store.snapshot().expect("the store reads");
        let track = snapshot.runs.get(&run).and_then(|run| run.tracks.get(&lane.track)).expect("the track is there");
        let read = track.items(None, store.cache()).expect("the track reads");
        let current = |payload: &[u8]| {
            let reading: MeterReading = decode(payload).expect("a reading");
            Current::new((reading.current.to_f64() * 1_000.0).round() as i32)
        };
        Track {
            currents: read.items.iter().map(|item| current(&item.payload)).collect(),
            gaps: Count::new(u32::try_from(store.gaps(run, lane.track).len()).expect("few gaps")),
        }
    }
}

impl Track {
    /// The currents a test measured: without those of the idle dongle before.
    fn measured(&self) -> &[Current] {
        let idle = self.currents.iter().take_while(|current| current.get() == 0).count();
        &self.currents[idle..]
    }

    /// [Self::measured], a value told again counted once: an observation that opens tells the value now.
    fn moves(&self) -> Vec<Current> {
        let mut moves = self.measured().to_vec();
        moves.dedup();
        moves
    }
}

/// The meter's reading, by its name in the live values.
fn reading() -> LiveItem {
    LiveItem { role: ROLE.to_owned(), name: "meter.reading".to_owned() }
}

/// `count` currents from `first` on, 10 mA apart, all in the range that shows as amperes with three digits.
fn currents(first: i32, count: i32) -> Vec<Current> {
    (0..count).map(|n| Current::new(first + 10 * n)).collect()
}

/// `current` as a panel writes it: "1.310".
fn amps(current: Current) -> String {
    format!("{:.3}", f64::from(current.get()) / 1_000.0)
}

/// The power at 5 V as the farm's sum writes it, to 10 mW.
fn watts(current: Current) -> String {
    format!("{:.2}", f64::from(current.get()) * 5.0 / 1_000.0)
}

#[test]
fn each_value_is_once_on_the_track_with_the_farm_and_two_panels_open() {
    let stand = Stand::on_a_hub();
    let mut farm = stand.bench.show(Box::new(FarmWidget::default()), vec2(1_310.0, 640.0));
    until(&mut farm, "the dongle", |h| shows(h, "1 live"));
    let (mut meter, mut power) = (stand.open("portwright-meter"), stand.open("portwright-power"));
    let measured = currents(1_310, 8);
    for &current in &measured {
        stand.measure(current);
        until(&mut farm, "the sum in the farm", |h| shows(h, &watts(current)));
        until(&mut meter, "the current in Meter", |h| shows(h, &amps(current)));
        until(&mut power, "the current in Power", |h| shows(h, &amps(current)));
    }
    let track = stand.track();
    assert_eq!(track.measured(), measured, "{track:?}");
    assert_eq!(track.gaps, Count::new(0), "nothing was lost");
}

#[test]
fn another_panel_writes_from_the_next_value_on_when_the_one_that_wrote_closes() {
    let stand = Stand::mounted();
    let (mut meter, mut power) = (stand.open("portwright-meter"), stand.open("portwright-power"));
    let measured = currents(1_310, 6);
    let (before, after) = measured.split_at(3);
    for &current in before {
        stand.follow(&mut meter, &[current]);
        until(&mut power, "the current in Power", |h| shows(h, &amps(current)));
    }
    assert_eq!(stand.track().measured(), before);
    drop(meter);
    for (index, &current) in after.iter().enumerate() {
        stand.follow(&mut power, &[current]);
        assert_eq!(stand.track().measured(), &measured[..=before.len() + index], "at once, and none twice");
    }
}

#[test]
fn a_link_that_drops_and_comes_back_leaves_one_gap() {
    let stand = Stand::mounted();
    let mut meter = stand.open("portwright-meter");
    let measured = currents(1_310, 6);
    let (before, after) = measured.split_at(3);
    stand.follow(&mut meter, before);
    stand.bench.unplug();
    until(&mut meter, "the dongle to be gone", |h| shows(h, "Not connected."));
    stand.clock.move_on(Millis::new(2_000));
    // seen by nobody, then told as the value now
    stand.measure(after[0]);
    stand.bench.plug();
    until(&mut meter, "the dongle to be back", |h| shows(h, &amps(after[0])));
    stand.follow(&mut meter, &after[1..]);
    let track = stand.track();
    assert_eq!((track.moves(), track.gaps), (measured, Count::new(1)), "{track:?}");
}

#[test]
fn a_dongle_that_restarts_keeps_the_values_from_before() {
    let mut stand = Stand::mounted();
    let mut meter = stand.open("portwright-meter");
    // two seconds: the clock of the dongle then goes back by more than a late value may
    let before = currents(1_310, 20);
    stand.follow(&mut meter, &before);
    stand.bench.unplug();
    until(&mut meter, "the dongle to be gone", |h| shows(h, "Not connected."));
    stand.bench.mock = MockPortwright::start();
    let after = currents(1_610, 3);
    stand.measure(after[0]);
    stand.bench.plug();
    until(&mut meter, "the dongle to be back", |h| shows(h, &amps(after[0])));
    stand.follow(&mut meter, &after[1..]);
    let track = stand.track();
    assert_eq!((track.moves(), track.gaps), ([before, after].concat(), Count::new(1)), "{track:?}");
}

#[test]
fn a_project_saved_with_an_open_panel_holds_no_live_track() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let stand = Stand::on_files(folder.path());
    let mut meter = stand.open("portwright-meter");
    let measured = currents(1_310, 3);
    stand.follow(&mut meter, &measured);
    assert_eq!(stand.track().measured(), measured, "the live track is there");
    let live = stand.live().track(&reading()).expect("it has a track").track;
    let file = folder.path().join("bench.wwt");
    let path = ProjectPathOwned(MaxLen::new(file.to_str().expect("a path in UTF-8").to_owned()).expect("a short path"));
    let (served, cx) = (stand.bench.commands.clone().served(), CallContext::local());
    block_on(served.session().project().save_as(&cx, path.clone())).expect("it is saved");
    block_on(served.session().project().close(&cx)).expect("it is closed");
    block_on(served.session().open(&cx, path)).expect("it opens again");

    let snapshot = stand.bench.commands.captures().store().snapshot().expect("the project reads");
    let is_saved = snapshot.runs.values().any(|run| run.tracks.contains_key(&live));
    assert!(!is_saved, "a track has the same identity in a recording, and nothing was recorded");
    assert!(stand.track().measured().is_empty(), "the live values went with their project");
    let next = currents(1_410, 2);
    stand.follow(&mut meter, &next);
    assert_eq!(stand.track().moves(), next, "the open panel goes on in the project now shown");
}
