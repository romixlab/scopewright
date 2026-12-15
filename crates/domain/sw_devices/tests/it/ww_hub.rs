//! The port to a real WireWeaver hub, with a device of the test's own behind it.

use sw_devices::{Found, HubAt, HubPort, PortError, Presence, Route, WwHub};
use sw_hub_testkit::{FIRMWARE, TestHub};
use tokio::sync::watch;

fn port(hub: &TestHub) -> WwHub {
    WwHub::new(HubAt::Socket(hub.socket())).expect("the port's runtime")
}

/// The lists the port tells, the latest kept; `None` before the first and once it told that the hub went away.
type Lists = watch::Receiver<Option<Vec<Found>>>;

fn followed(port: &WwHub) -> Lists {
    let (tell, told) = watch::channel(None);
    port.follow(std::sync::Arc::new(move |found: Option<&[Found]>| {
        tell.send_replace(found.map(<[Found]>::to_vec));
    }));
    told
}

/// Waits until the port tells that the device of `key` stands as `presence`; the device then.
async fn told(lists: &mut Lists, key: &str, presence: Presence) -> Found {
    let stands = |found: &Found| found.key == key && found.presence == presence;
    let list = lists
        .wait_for(|list| list.iter().flatten().any(stands))
        .await
        .expect("the port tells while it lives");
    list.iter().flatten().find(|found| stands(found)).expect("the list waited for").clone()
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
async fn without_a_hub_the_port_says_so() {
    let hub = TestHub::start("port-gone");
    let port = port(&hub);
    port.devices().await.expect("the hub answers");
    hub.stop().await;
    assert!(matches!(port.devices().await, Err(PortError::NoHub)), "the hub is gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hub_that_goes_away_is_told() {
    let hub = TestHub::start("port-lost");
    let port = port(&hub);
    let mut lists = followed(&port);
    lists.wait_for(Option::is_some).await.expect("the port tells while it lives");
    hub.stop().await;
    lists.wait_for(Option::is_none).await.expect("the port tells while it lives");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_the_hub_does_not_know_opens_nothing() {
    let hub = TestHub::start("port-unknown");
    let port = port(&hub);
    let refused = port.open("usb:1209:0001:nobody").await;
    assert!(matches!(refused, Err(PortError::UnknownDevice)), "{:?}", refused.err());
    hub.stop().await;
}
