//! Where the devices are found: with the hub and without, none found, a command that takes its time.

use crate::{click, disabled, panel, plug, read_again, session, session_on};
use egui_kittest::kittest::Queryable as _;
use std::sync::Arc;
use sw_devices::{FakeHub, Follower, HubPort, Listing, PortError, Route};
use wire_weaver::call::BoxFuture;
use wire_weaver::slot::MountBackend;

#[test]
fn without_a_running_hub_the_devices_are_listed_and_the_hub_found_later() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    hub.set_running(false);
    let mut h = panel(&session_on(hub.clone()));
    h.get_by_label("Found (1)");
    h.get_by_label("no hub");
    assert!(!disabled(&h, "Connect"), "a device found directly connects");

    hub.set_running(true);
    read_again(&mut h);
    h.get_by_label("hub");
    assert!(h.query_by_label("no hub").is_none());
}

#[test]
fn debug_probes_are_a_source_off_that_says_why() {
    let mut h = panel(&session_on(Arc::new(FakeHub::new())));
    for source in ["USB", "LAN", "this app"] {
        h.get_by_label(source);
    }
    h.get_by_label("RTT").hover();
    h.run_steps(60);
    assert!(
        h.query_by_label_contains("RTT devices show only through a running hub").is_some(),
        "the tooltip says why"
    );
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
fn devices_that_cannot_be_read_say_so_and_come_back() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub.clone()));
    h.get_by_label("Found (1)");
    hub.set_failing(true);
    read_again(&mut h);
    assert!(
        h.query_by_label("Found (1)").is_some(),
        "a read failing for a busy hub is tried again before it shows"
    );
    // Four tries wait 1.75 s at most between them: 7 steps of a quarter second.
    h.run_steps(8);
    assert!(h.query_by_label_contains("The devices could not be read").is_some());
    assert!(h.query_by_label("Found (1)").is_none());
    hub.set_failing(false);
    // A read that failed is tried again a second later.
    h.run_steps(4);
    h.get_by_label("Found (1)");
}

#[test]
fn a_session_without_devices_says_so() {
    let h = panel(&session());
    assert!(h.query_by_label_contains("This session reaches no devices").is_some());
}

#[test]
fn a_hub_that_finds_nothing_says_so() {
    let h = panel(&session_on(Arc::new(FakeHub::new())));
    h.get_by_label("No device found");
}

/// A hub whose devices never finish opening.
struct SlowHub(FakeHub);

impl HubPort for SlowHub {
    fn devices(&self) -> BoxFuture<'_, Result<Listing, PortError>> {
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

    fn move_to<'a>(&'a self, key: &'a str, to: Route) -> BoxFuture<'a, Result<(), PortError>> {
        self.0.move_to(key, to)
    }
    fn discover(&self) -> BoxFuture<'_, Result<(), PortError>> {
        self.0.discover()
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

/// On Windows the LAN waits for Discover (DEV-18): the badge says so, Discover starts the search and is then off.
#[test]
fn discover_starts_the_search_of_the_lan() {
    let hub = Arc::new(FakeHub::new());
    hub.wait_for_discover();
    let mut h = panel(&session_on(hub.clone()));
    h.get_by_label("LAN").hover();
    h.run_steps(60);
    assert!(
        h.query_by_label_contains("Discover starts the search").is_some(),
        "the LAN badge says why it is off"
    );
    assert!(!disabled(&h, "Discover"));

    click(&mut h, "Discover");
    read_again(&mut h);
    assert!(disabled(&h, "Discover"), "the LAN is searched already");
}

#[test]
fn discover_is_off_where_the_lan_is_searched_from_the_start() {
    let h = panel(&session_on(Arc::new(FakeHub::new())));
    assert!(disabled(&h, "Discover"));
}
