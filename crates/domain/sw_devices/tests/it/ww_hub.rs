//! The port to a real WireWeaver hub, with a device of the test's own behind it, served in the test's process.

use std::path::PathBuf;
use sw_api::sw_devices_api::{OlderSide, SpokenLayer};
use sw_devices::{Found, HubAt, HubPort, Listing, MoveRefusal, PortError, Presence, Route, WwHub};
use sw_hub_testkit::{ANSWER_MAX, FIRMWARE, OldDevice, TestHub};
use tokio::sync::watch;

fn port(hub: &TestHub) -> WwHub {
    port_at(hub.socket())
}

fn port_at(path: PathBuf) -> WwHub {
    let at = HubAt::Socket { path, answer_max: ANSWER_MAX };
    WwHub::new(at).expect("the port's runtime")
}

/// The listings the port tells, the latest kept; `None` before the first and while the devices cannot be read.
type Lists = watch::Receiver<Option<Listing>>;

fn followed(port: &WwHub) -> Lists {
    let (tell, told) = watch::channel(None);
    port.follow(std::sync::Arc::new(move |listing: Option<&Listing>| {
        tell.send_replace(listing.cloned());
    }));
    told
}

/// The devices of `listing`, none before the first.
fn found(listing: Option<&Listing>) -> impl Iterator<Item = &Found> {
    listing.into_iter().flat_map(|listing| &listing.found)
}

/// Waits until the port tells that the device of `key` stands as `presence`; the device then.
async fn told(lists: &mut Lists, key: &str, presence: Presence) -> Found {
    let stands = |device: &Found| device.key == key && device.presence == presence;
    let listing = lists
        .wait_for(|listing| found(listing.as_ref()).any(stands))
        .await
        .expect("the port tells while it lives");
    found(listing.as_ref()).find(|device| stands(device)).expect("the listing waited for").clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_opens_through_the_hub_and_closes() {
    let hub = TestHub::start("port-open");
    let port = port(&hub);
    let mut lists = followed(&port);

    port.open(hub.key()).await.expect("the hub has the device");
    let open = told(&mut lists, hub.key(), Presence::Open).await;
    assert_eq!(open.route, Some(Route::Hub));
    assert_eq!(open.firmware.as_deref(), Some(FIRMWARE));

    port.close(hub.key()).await.expect("the device lets go");
    let closed = told(&mut lists, hub.key(), Presence::Present).await;
    assert_eq!(closed.route, None);
    assert_eq!(closed.firmware.as_deref(), Some(FIRMWARE), "known until it is unplugged");
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_another_program_opened_is_busy() {
    let hub = TestHub::start("port-busy");
    let (ours, other) = (port(&hub), port(&hub));
    let mut lists = followed(&ours);
    other.open(hub.key()).await.expect("the hub has the device");
    let busy = told(&mut lists, hub.key(), Presence::Busy).await;
    assert_eq!(busy.route, Some(Route::Hub));

    ours.open(hub.key()).await.expect("the hub shares it");
    told(&mut lists, hub.key(), Presence::Open).await;
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_blinks_open_or_not() {
    let hub = TestHub::start("port-identify");
    let port = port(&hub);
    port.identify(hub.key()).await.expect("over a connection of its own");
    assert_eq!(hub.blinked(), 1);
    port.open(hub.key()).await.expect("the hub has the device");
    port.identify(hub.key()).await.expect("over the open one");
    assert_eq!(hub.blinked(), 2);
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_hub_the_devices_of_this_process_are_listed() {
    let hub = TestHub::start("port-no-hub");
    let nowhere = tempfile::tempdir().expect("a directory without a hub");
    let port = port_at(nowhere.path().join("hub.sock"));
    let listing = port.devices().await.expect("no hub is needed");
    assert!(!listing.sources.hub, "no hub runs there");
    let device = listing.found.iter().find(|device| device.key == hub.key());
    assert_eq!(device.map(|device| device.presence), Some(Presence::Present), "served in this process: {listing:?}");

    let mut lists = followed(&port);
    port.open(hub.key()).await.expect("the device itself answers");
    let open = told(&mut lists, hub.key(), Presence::Open).await;
    assert_eq!(open.route, Some(Route::Direct));
    assert_eq!(open.firmware.as_deref(), Some(FIRMWARE));
    hub.stop().await;
}

/// That `refused` says older firmware by its link.
fn assert_older_firmware<T>(refused: Result<T, PortError>) {
    match refused {
        Err(PortError::Mismatch(mismatch)) => {
            assert_eq!((mismatch.layer, mismatch.older), (SpokenLayer::Link, OlderSide::Firmware));
        }
        Err(e) => panic!("the cause lost its type: {e}"),
        Ok(_) => panic!("the firmware is too old to be opened"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn older_firmware_is_told_as_such_and_opens_once_updated() {
    let old = OldDevice::start("port-old");
    let nowhere = tempfile::tempdir().expect("a directory without a hub");
    let port = port_at(nowhere.path().join("hub.sock"));
    let key = old.key();
    port.devices().await.expect("no hub is needed");
    assert_older_firmware(port.open(&key).await);
    assert_older_firmware(port.identify(&key).await);

    let updated = old.update().await;
    assert_eq!(updated.key(), key);
    port.devices().await.expect("no hub is needed");
    port.open(&key).await.expect("the new firmware answers");
    updated.stop().await;
}

/// The hub says of such a device only that it knows none.
#[tokio::test(flavor = "multi_thread")]
async fn older_firmware_behind_a_hub_is_told_as_such() {
    let hub = TestHub::start("port-old-beside");
    let old = OldDevice::start("port-old-behind");
    let port = port(&hub);
    let listing = port.devices().await.expect("the hub runs");
    assert!(listing.found.iter().any(|found| found.key == old.key()), "{listing:?}");
    assert_older_firmware(port.open(&old.key()).await);
    port.open(hub.key()).await.expect("the hub's other device opens");
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hub_that_goes_away_is_told() {
    let hub = TestHub::start("port-lost");
    let port = port(&hub);
    let mut lists = followed(&port);
    let running = |listing: &Option<Listing>| listing.as_ref().map(|listing| listing.sources.hub);
    lists
        .wait_for(|listing| running(listing) == Some(true))
        .await
        .expect("the port tells while it lives");
    hub.stop().await;
    lists
        .wait_for(|listing| running(listing) == Some(false))
        .await
        .expect("the port tells while it lives");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_the_hub_does_not_know_opens_nothing() {
    let hub = TestHub::start("port-unknown");
    let port = port(&hub);
    let refused = port.open("usb:1209:0001:nobody").await;
    assert!(matches!(refused, Err(PortError::UnknownDevice)), "{:?}", refused.err());
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_moves_only_when_open_and_says_why_it_stays() {
    let hub = TestHub::start("port-move");
    let port = port(&hub);
    let mut lists = followed(&port);
    assert!(matches!(port.move_to(hub.key(), Route::Hub).await, Err(PortError::NotOpen)));

    port.open(hub.key()).await.expect("the hub has the device");
    told(&mut lists, hub.key(), Presence::Open).await;
    // Opened by its hub key, it has no way of its own to the device.
    let stayed = port.move_to(hub.key(), Route::Direct).await;
    assert!(
        matches!(&stayed, Err(PortError::Move { refusal: MoveRefusal::Stayed, reason }) if !reason.is_empty()),
        "{stayed:?}"
    );
    port.move_to(hub.key(), Route::Hub).await.expect("it is there already");
    let open = told(&mut lists, hub.key(), Presence::Open).await;
    assert_eq!(open.route, Some(Route::Hub));
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_port_with_a_hub_of_its_own_searches_no_lan() {
    let hub = TestHub::start("port-no-lan");
    let port = port(&hub);
    let sources = port.devices().await.expect("the hub runs").sources;
    assert!(!sources.lan && !sources.discover, "no LAN, now or on Discover: {sources:?}");
    assert!(matches!(port.discover().await, Err(PortError::NoLan)));
    hub.stop().await;
}
