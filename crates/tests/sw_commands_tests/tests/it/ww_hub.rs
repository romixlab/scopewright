//! `capture.record` through a real WireWeaver hub: a device with a clock of its own, connected under a role.

use crate::record::sources;
use crate::{Bench, TokioTasks};
use std::future::poll_fn;
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api_types::{DeviceKeyOwned, RoleOwned, SessionTime, TapeRun};
use sw_capture::Captures;
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_commands::{Commands, Served};
use sw_devices::{HubAt, HubPort as _, Listing, WwHub};
use sw_devices_api::Hub as _;
use sw_hub_testkit::{ANSWER_MAX, CLOCK, TestHub};
use sw_session_host::Clock;
use tokio::sync::watch;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::origins::DeviceMicros;
use ww_si::{Count, Nanos};

/// The session time of every moment of these tests, in nanoseconds: real I/O takes no time of the session.
const NOW: i64 = 5_000_000;

/// A session clock that stands still.
struct StillClock;

impl Clock for StillClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(NOW))
    }

    fn wall_zero(&self) -> sw_commands::Tick {
        sw_commands::Tick(0)
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }
}

/// A session whose role `dut` is the device behind `hub`, open; the store it records into.
async fn connected(hub: &TestHub) -> (Served, Captures) {
    let actors = Actors::new("roman", Settings::default(), StillClock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), Arc::new(StillClock), Arc::new(TokioTasks), [7; 16]);
    let at = HubAt::Socket { path: hub.socket(), answer_max: ANSWER_MAX };
    let port = Arc::new(WwHub::new(at).expect("the port's runtime"));
    let (tell, mut lists) = watch::channel(Vec::new());
    port.follow(Arc::new(move |listing: Option<&Listing>| {
        tell.send_replace(listing.into_iter().flat_map(|listing| &listing.found).map(|found| found.key.clone()).collect());
    }));
    commands.use_hub(port.clone());
    // the hub lists a device of the test's process once it was opened
    port.open(hub.key()).await.expect("the hub has the device");
    lists
        .wait_for(|keys| keys.iter().any(|key| key == hub.key()))
        .await
        .expect("the port tells while it lives");
    let captures = commands.captures();
    let served = commands.served();
    let cx = Bench::person();
    let role = RoleOwned(MaxLen::new("dut".to_owned()).expect("short"));
    let key = DeviceKeyOwned(MaxLen::new(hub.key().to_owned()).expect("short"));
    served.hub().bind(&cx, role.clone(), key).await.expect("the hub has the device");
    served.hub().connect(&cx, role).await.expect("the device opens");
    (served, captures)
}

/// When each item of the run `at` starts, by track, once there are `count` of them.
async fn starts(captures: &Captures, at: TapeRun, count: usize) -> Vec<Vec<i64>> {
    let store = captures.store();
    let mut changes = store.subscribe();
    loop {
        // the first look is ready at once; `captures` holds the store meanwhile
        poll_fn(|cx| changes.poll_changed(cx)).await;
        let snapshot = store.snapshot().expect("the store is readable");
        let run = snapshot.runs.get(&at.run).expect("the run is written");
        let read = run.tracks.values().map(|track| track.items(None, store.cache()).expect("the track reads").items);
        let starts: Vec<Vec<i64>> = read.map(|items| items.iter().map(|item| item.start).collect()).collect();
        if starts.iter().map(Vec::len).sum::<usize>() >= count {
            return starts;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stamped_item_stands_at_its_devices_time_and_one_without_a_stamp_at_its_arrival() {
    let hub = TestHub::start("record-clock");
    let (served, captures) = connected(&hub).await;
    let spec = RecordSpecOwned {
        sources: Some(sources("dut", &["level", "count"])),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = served.capture().record(&Bench::person(), spec).await.expect("a tape").at();

    hub.send_level(DeviceMicros::from_raw(CLOCK.raw() - 2_000), true);
    hub.send_level(DeviceMicros::from_raw(CLOCK.raw() - 500), false);
    hub.send_count(Count::new(7));
    let mut starts = starts(&captures, tape, 3).await;
    starts.sort_unstable();
    assert_eq!(starts, [vec![NOW - 2_000_000, NOW - 500_000], vec![NOW]]);
    hub.stop().await;
}

/// A session on a hub of its own searches no LAN, so `hub.discover` is refused (DEV-18).
#[tokio::test(flavor = "multi_thread")]
async fn discover_on_a_hub_of_its_own_is_refused() {
    let hub = TestHub::start("discover-no-lan");
    let (served, _captures) = connected(&hub).await;
    let cx = Bench::person();
    let sources = served.hub().sources(&cx).await.expect("the sources");
    assert!(!sources.lan && !sources.discover, "{sources:?}");
    let refused = served.hub().discover(&cx).await;
    assert!(
        matches!(refused, Err(wire_weaver::call::CallError::Api(sw_devices_api::HubError::NoLan))),
        "{refused:?}"
    );
    hub.stop().await;
}
