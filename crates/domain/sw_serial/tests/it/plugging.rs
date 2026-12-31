//! The list: names, plugging in and out, and what an open port does then.

use crate::bench::{Bench, KEY, Wire, adapter};
use futures_lite::StreamExt as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use sw_devices::{FakeHub, HubPort as _, Presence, Serial};
use sw_serial::PcPort;
use ww_api::mount::MountPresenceOwned;

#[tokio::test]
async fn a_port_is_listed_by_the_name_a_person_knows() {
    let built_in = PcPort {
        name: "ttyS0".to_owned(),
        path: "/nowhere/ttyS0".into(),
        usb: None,
        driver: None,
    };
    let bench = Bench::beside(Arc::new(sw_devices::NoDevices), vec![built_in, adapter("ttyUSB0", "/nowhere/ttyUSB0".into())]);
    let found = bench.found().await;
    let [usb, built_in] = found.as_slice() else {
        panic!("two ports: {found:?}")
    };
    assert_eq!((usb.key.as_str(), usb.product.as_str(), usb.serial.as_str()), (KEY, "FTDI TTL232R", "A1B2"));
    assert_eq!(usb.location.as_deref(), Some("usb 3-1.2 ttyUSB0"));
    assert_eq!(usb.firmware.as_deref(), Some("driver ftdi_sio"));
    assert_eq!((built_in.product.as_str(), built_in.serial.as_str()), ("Serial port", "ttyS0"));
    assert!(found.iter().all(|port| port.presence == Presence::Present));
}

#[tokio::test]
async fn a_port_of_a_wire_weaver_device_names_it() {
    let hub = FakeHub::new();
    let wire = Wire::new();
    let device = Bench::with(&wire).open().await.0;
    let whole = hub.plug("portwright", "A1B2", device);
    let mut port = adapter("ttyACM0", "/nowhere/ttyACM0".into());
    let ids = whole.split(':').nth(1).zip(whole.split(':').nth(2)).expect("a USB key");
    let id = |text| u16::from_str_radix(text, 16).expect("a USB id");
    let usb = port.usb.as_mut().expect("an adapter");
    (usb.vid, usb.pid) = (id(ids.0), id(ids.1));
    let bench = Bench::beside(Arc::new(hub), vec![port]);
    let found = bench.found().await;
    let port = found.iter().find(|found| found.key.starts_with("serial:")).expect("listed");
    assert_eq!(port.location.as_deref(), Some("usb 3-1.2 ttyACM0, part of portwright A1B2"));
}

#[tokio::test]
async fn the_list_follows_plugging_and_says_when_the_system_refuses() {
    let bench = Bench::beside(Arc::new(sw_devices::NoDevices), Vec::new());
    let told = Arc::new(AtomicUsize::new(0));
    let last = Arc::new(Mutex::new(None));
    let (count, keep) = (Arc::clone(&told), Arc::clone(&last));
    bench.ports.follow(Arc::new(move |listing| {
        count.fetch_add(1, Ordering::Relaxed);
        *keep.lock().expect("no panic") = listing.cloned();
    }));
    let seen = |told_before: usize| {
        let listing = last.lock().expect("no panic").clone().expect("listed");
        (told.load(Ordering::Relaxed) - told_before, listing.found.len(), listing.sources.serial)
    };
    assert_eq!(seen(0), (1, 0, Serial::Listed));
    bench.plugged.set(Some(vec![adapter("ttyUSB0", "/nowhere/ttyUSB0".into())]));
    bench.ports.relist();
    bench.ports.relist();
    assert_eq!(seen(1), (1, 1, Serial::Listed), "told once for one change");
    bench.plugged.set(None);
    bench.ports.relist();
    assert_eq!(seen(2), (1, 0, Serial::Off("no ports today".to_owned())));
}

#[tokio::test]
async fn an_unplugged_port_comes_back_under_its_key_with_its_settings() {
    let wire = Wire::new();
    let bench = Bench::with(&wire);
    let port = bench.open().await;
    let mut presence = port.0.presence_changes();
    let mut there = async || matches!(presence.next().await, Some(Ok(MountPresenceOwned::Up { .. })));
    assert!(there().await);
    port.configure(&crate::bench::config(57_600)).await.expect("set");
    let mut received = port.rx().await.expect("open");

    drop(wire);
    assert!(received.chunk().await.is_none(), "the stream ends");
    assert!(!there().await, "the device is gone before the list says so");
    bench.plugged.set(Some(Vec::new()));
    bench.ports.relist();
    assert!(port.rx().await.is_err(), "there is no port to open");

    let wire = Wire::new();
    bench.plugged.set(Some(vec![adapter("ttyUSB7", wire.path.clone())]));
    bench.ports.relist();
    assert!(there().await, "the same device, under another name of the system");
    assert_eq!(bench.found().await[0].presence, Presence::Open);
    let mut received = port.rx().await.expect("open again");
    wire.far.write_all(b"back").expect("written");
    assert_eq!(received.text(4).await, b"back");
    assert_eq!(rustix::termios::tcgetattr(&wire.near).expect("asked").output_speed(), 57_600);
}
