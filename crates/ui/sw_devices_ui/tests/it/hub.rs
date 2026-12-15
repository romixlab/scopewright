//! The hub behind the panel: none running, none found, a command that takes its time.

use crate::{click, disabled, panel, plug, read_again, session, session_on};
use egui_kittest::kittest::Queryable as _;
use std::sync::Arc;
use sw_devices::{FakeHub, Follower, Found, HubPort, PortError};
use wire_weaver::call::BoxFuture;
use wire_weaver::slot::MountBackend;

#[test]
fn without_a_running_hub_the_panel_says_so_and_finds_it_later() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    hub.set_running(false);
    let mut h = panel(&session_on(hub.clone()));
    assert!(h.query_by_label_contains("The WireWeaver hub is not running").is_some());
    assert!(h.query_by_label("Connect").is_none());

    hub.set_running(true);
    read_again(&mut h);
    h.get_by_label("Found (1)");
    assert!(h.query_by_label_contains("The WireWeaver hub is not running").is_none());
}

/// The panel follows the session's changes (DEV-12): what the hub finds shows with no click and no wait for a timer.
#[test]
fn a_device_plugged_in_and_out_shows_without_a_click() {
    let hub = Arc::new(FakeHub::new());
    let mut h = panel(&session_on(hub.clone()));
    h.get_by_label("No device found");
    let key = plug(&hub, "0A1B");
    read_again(&mut h);
    h.get_by_label("Found (1)");
    h.get_by_label("Connect");
    assert!(h.query_by_label("unplugged").is_none());

    hub.unplug(&key);
    read_again(&mut h);
    h.get_by_label("unplugged");
    assert!(h.query_by_label("Connect").is_none_or(|_| disabled(&h, "Connect")), "nothing to connect");
}

#[test]
fn a_hub_that_goes_away_says_so_and_comes_back() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub.clone()));
    h.get_by_label("Found (1)");
    hub.set_running(false);
    read_again(&mut h);
    assert!(h.query_by_label_contains("The WireWeaver hub is not running").is_some());
    assert!(h.query_by_label("Found (1)").is_none());
    hub.set_running(true);
    read_again(&mut h);
    h.get_by_label("Found (1)");
}

#[test]
fn a_session_without_a_hub_says_so() {
    let h = panel(&session());
    assert!(h.query_by_label_contains("The WireWeaver hub is not running").is_some());
}

#[test]
fn a_hub_that_finds_nothing_says_so() {
    let h = panel(&session_on(Arc::new(FakeHub::new())));
    h.get_by_label("No device found");
}

/// A hub whose devices never finish opening.
struct SlowHub(FakeHub);

impl HubPort for SlowHub {
    fn devices(&self) -> BoxFuture<'_, Result<Vec<Found>, PortError>> {
        self.0.devices()
    }

    fn follow(&self, follower: Follower) {
        self.0.follow(follower);
    }

    fn open<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>> {
        Box::pin(std::future::pending())
    }

    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        self.0.close(key)
    }

    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        self.0.identify(key)
    }
}

#[test]
fn a_device_that_takes_its_time_to_open_shows_it_works() {
    let hub = SlowHub(FakeHub::new());
    plug(&hub.0, "0A1B");
    let mut h = panel(&session_on(Arc::new(hub)));
    click(&mut h, "Connect");
    h.get_by_label("working…");
    assert!(disabled(&h, "Connect"), "one command at a time");
    assert!(disabled(&h, "Identify"));
}
