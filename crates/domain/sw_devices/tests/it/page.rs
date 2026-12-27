//! The port of a browser page, to a device of the test's own over a real WebSocket.

use std::sync::Arc;
use sw_api::sw_devices_api::{OlderSide, SpokenLayer};
use sw_devices::{Found, HubPort, Listing, PageDevice, PortError, Presence, Route, Sources, UNKNOWN_PRODUCT};
use sw_hub_testkit::{BOARD, FIRMWARE, NetworkDevice, OldNetworkDevice, SteeredNetworkDevice};
use tokio::sync::watch;
use tokio::task::LocalSet;

fn port(url: &str) -> PageDevice {
    PageDevice::new(url, sw_hub_testkit::resolver(), Arc::new(|work| drop(tokio::spawn(work))))
}

fn followed(port: &PageDevice) -> watch::Receiver<Option<Listing>> {
    let (tell, told) = watch::channel(None);
    port.follow(Arc::new(move |listing: Option<&Listing>| {
        tell.send_replace(listing.cloned());
    }));
    told
}

/// The one device of the port, as listed now.
async fn device(port: &PageDevice) -> Found {
    let listing = port.devices().await.expect("a page always lists its device");
    assert_eq!(listing.sources, Sources::default(), "a page searches nowhere");
    let [device] = <[Found; 1]>::try_from(listing.found).expect("one device");
    device
}

#[tokio::test]
async fn the_device_of_a_page_shows_what_it_is_once_connected() {
    LocalSet::new()
        .run_until(async {
            let served = NetworkDevice::start();
            let port = port(&served.url());
            assert_eq!(port.key(), format!("ws:{}", served.address()));
            let before = device(&port).await;
            assert_eq!((before.product.as_str(), before.presence), (UNKNOWN_PRODUCT, Presence::Present));

            port.open(port.key()).await.expect("the device answers");
            let open = device(&port).await;
            assert_eq!(open.presence, Presence::Open);
            assert_eq!(open.route, Some(Route::Direct));
            assert_eq!(open.firmware.as_deref(), Some(FIRMWARE));
            assert_eq!(open.product, "sw_hub_testkit");
            assert!(open.api.is_some_and(|api| api.starts_with("sw_hub_testkit_api@")));

            assert_eq!(open.board.as_deref(), Some(BOARD));

            port.identify(port.key()).await.expect("it blinks");
            assert_eq!(served.blinked(), 1);

            port.close(port.key()).await.expect("the device lets go");
            let closed = device(&port).await;
            assert_eq!((closed.presence, closed.route), (Presence::Present, None));
            assert_eq!(closed.product, "sw_hub_testkit", "known from then on");
            port.open(port.key()).await.expect("it opens again");
        })
        .await;
}

/// No hub steers the clock of a page's device, so its `clock.time_map` has points only when the page does.
#[tokio::test]
async fn a_page_steers_the_clock_of_its_device() {
    LocalSet::new()
        .run_until(async {
            let served = SteeredNetworkDevice::start();
            let port = port(&served.url());
            port.open(port.key()).await.expect("the device answers");
            served.steered().await;
        })
        .await;
}

#[tokio::test]
async fn followers_learn_that_the_device_went_away() {
    LocalSet::new()
        .run_until(async {
            let served = NetworkDevice::start();
            let port = port(&served.url());
            let mut lists = followed(&port);
            port.open(port.key()).await.expect("the device answers");
            drop(served);
            let gone = |listing: &Option<Listing>| {
                listing
                    .as_ref()
                    .is_some_and(|l| l.found[0].firmware.is_some() && l.found[0].presence == Presence::Present)
            };
            lists.wait_for(gone).await.expect("the port tells while it lives");
        })
        .await;
}

#[tokio::test]
async fn a_device_that_takes_no_connection_says_what_to_do() {
    let free = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    let url = format!("ws://{}/ww", free.local_addr().expect("bound"));
    drop(free);
    let port = port(&url);
    let Err(PortError::Hub(refused)) = port.open(port.key()).await else {
        panic!("nothing listens there");
    };
    let refused = refused.to_string();
    assert!(refused.contains(&url) && refused.contains("one network client at a time"), "{refused}");
    assert!(refused.contains("allow this site to reach the local network"), "{refused}");
    assert_eq!(device(&port).await.presence, Presence::Present, "it can be tried again");
}

/// The device answers with the bytes of a real board whose firmware was older than the app.
#[tokio::test]
async fn older_firmware_is_told_as_such_and_opens_once_updated() {
    LocalSet::new()
        .run_until(async {
            let old = OldNetworkDevice::start();
            let port = port(&old.url());
            for refused in [port.open(port.key()).await.map(drop), port.identify(port.key()).await] {
                let Err(PortError::Mismatch(mismatch)) = refused else {
                    panic!("the cause keeps its type: {refused:?}");
                };
                assert_eq!((mismatch.layer, mismatch.older), (SpokenLayer::Link, OlderSide::Firmware));
                let told = mismatch.to_string();
                assert!(!told.contains("one network client"), "{told}");
            }
            assert_eq!(device(&port).await.presence, Presence::Present, "it can be tried again");

            let _updated = old.update().await;
            port.open(port.key()).await.expect("the new firmware answers");
        })
        .await;
}

#[tokio::test]
async fn a_page_has_one_device_and_no_hub() {
    let port = port("ws://10.0.0.1/ww");
    assert!(matches!(port.open("ws:10.0.0.2").await, Err(PortError::UnknownDevice)));
    assert!(matches!(port.discover().await, Err(PortError::NoLan)));
    assert!(matches!(port.move_to(port.key(), Route::Hub).await, Err(PortError::Move { .. })));
}
