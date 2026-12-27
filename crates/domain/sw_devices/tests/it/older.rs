//! A device whose firmware was built on wire_weaver 0.20.1, the link's generation before holds: it connects and works.

use std::sync::Arc;
use sw_devices::{HubPort, PageDevice, Presence};
use sw_hub_testkit::{BOARD, FIRMWARE, RecordedDevice};
use tokio::task::LocalSet;

/// The talk with `sw_hub_testkit::NetworkDevice` built on wire_weaver 0.20.1. To record another, serve such a device and
/// run this test with its address in `SW_RECORD_DEVICE`: it writes the file anew.
const TALK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/device-ww-0.20.1.txt");

/// Opens the device at `url`, reads what it is, blinks it and closes it.
async fn uses(url: &str) {
    let port = PageDevice::new(url, sw_hub_testkit::resolver(), Arc::new(|work| drop(tokio::spawn(work))));
    port.open(port.key()).await.expect("the older device answers");
    let listing = port.devices().await.expect("a page always lists its device");
    let device = &listing.found[0];
    assert_eq!(device.presence, Presence::Open);
    assert_eq!(device.product, "sw_hub_testkit");
    assert_eq!(device.firmware.as_deref(), Some(FIRMWARE));
    assert_eq!(device.board.as_deref(), Some(BOARD));
    port.identify(port.key()).await.expect("it blinks");
    port.close(port.key()).await.expect("the device lets go");
}

#[tokio::test]
async fn a_device_of_wire_weaver_0_20_connects_and_works() {
    LocalSet::new()
        .run_until(async {
            if let Ok(url) = std::env::var("SW_RECORD_DEVICE") {
                let (device, recording) = RecordedDevice::records(url);
                uses(&device.url()).await;
                std::fs::write(TALK, recording.text()).expect("the recording is written");
                return;
            }
            let recording = std::fs::read_to_string(TALK).expect("the recording is in the repo");
            let device = RecordedDevice::plays(&recording);
            uses(&device.url()).await;
            assert_eq!(device.difference(), None);
        })
        .await;
}
