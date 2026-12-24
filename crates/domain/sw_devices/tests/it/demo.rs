//! [DemoPort]: the pretend device is listed while it is plugged in, and never by itself.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use sw_devices::{DemoDevice, DemoMaker, DemoPort, FakeHub, Found, HubPort, Listing, PortError, Presence, Route};
use sw_fake_device::FakePortwright;
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::slot::MountBackend;
use ww_si::Millis;

/// Makes devices that do nothing, and counts them.
#[derive(Default)]
struct Maker {
    started: AtomicU64,
}

struct Still;

impl DemoMaker for Maker {
    fn start(&self) -> BoxFuture<'_, Result<Arc<dyn DemoDevice>, Error>> {
        self.started.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Ok(Arc::new(Still) as Arc<dyn DemoDevice>) })
    }
}

impl DemoDevice for Still {
    fn found(&self) -> Found {
        Found {
            key: String::new(),
            product: "demo".to_owned(),
            short_name: None,
            board: None,
            serial: "DEMO".to_owned(),
            api: None,
            presence: Presence::Present,
            location: None,
            firmware: None,
            route: None,
            holder: None,
        }
    }

    fn api(&self) -> Arc<dyn MountBackend> {
        Arc::new(FakePortwright::new())
    }

    fn advance(&self, _by: Millis<u32>) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async { Ok(()) })
    }
}

/// A port with one real device, what it told its follower, and its maker.
fn port() -> (DemoPort, Arc<Mutex<Vec<Vec<String>>>>, Arc<Maker>) {
    let hub = FakeHub::new();
    hub.plug("portwright", "PW", Arc::new(FakePortwright::new()));
    let maker = Arc::new(Maker::default());
    let port = DemoPort::new(Arc::new(hub), maker.clone());
    let told: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let sink = told.clone();
    port.follow(Arc::new(move |listing: Option<&Listing>| {
        let products = listing.map(|listing| listing.found.iter().map(|found| found.product.clone()).collect());
        sink.lock().expect("no panic").push(products.unwrap_or_default());
    }));
    (port, told, maker)
}

async fn demo_of(port: &DemoPort) -> Option<Found> {
    let listing = port.devices().await.expect("readable");
    listing.found.into_iter().find(|found| found.product == "demo")
}

#[tokio::test]
async fn the_device_is_listed_only_while_it_is_plugged_in() {
    let (port, told, maker) = port();
    let last = || told.lock().expect("no panic").last().cloned().expect("told");
    assert!(demo_of(&port).await.is_none());
    assert_eq!(maker.started.load(Ordering::Relaxed), 0, "nothing starts by itself");

    let plug = port.plug_demo().await.expect("starts").expect("has one");
    assert_eq!(last(), ["demo", "portwright"]);
    let second = port.plug_demo().await.expect("starts").expect("has one");
    assert_eq!((plug.key(), maker.started.load(Ordering::Relaxed)), (second.key(), 1), "one shared device");

    drop(plug);
    assert!(demo_of(&port).await.is_some(), "the second still holds it");
    let device = second.device();
    drop(second);
    assert_eq!(last(), ["portwright"]);
    assert!(device.upgrade().is_none(), "the device ended");
}

#[tokio::test]
async fn it_opens_and_closes_as_any_device_and_a_later_one_is_another() {
    let (port, ..) = port();
    let plug = port.plug_demo().await.expect("starts").expect("has one");
    let key = plug.key().to_owned();
    port.open(&key).await.expect("opens");
    let open = demo_of(&port).await.expect("listed");
    assert_eq!((open.presence, open.route), (Presence::Open, Some(Route::Direct)));
    port.close(&key).await.expect("closes");
    assert_eq!(demo_of(&port).await.expect("listed").presence, Presence::Present);
    drop(plug);

    let next = port.plug_demo().await.expect("starts").expect("has one");
    assert_ne!(next.key(), key);
    assert!(matches!(port.open(&key).await, Err(PortError::UnknownDevice)));
    assert!(matches!(port.move_to(next.key(), Route::Hub).await, Err(PortError::Move { .. })));
}

#[tokio::test]
async fn a_port_without_a_demo_plugs_none() {
    assert!(FakeHub::new().plug_demo().await.expect("answers").is_none());
}
