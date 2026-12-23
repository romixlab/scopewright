//! The edges of a pin: a stream opened with arguments a recording fills in (GPIO-2).

use futures_lite::future::block_on;
use sw_devices::{Blocked, device_streams};
use sw_mock_portwright::MockPortwright;
use wire_weaver::CallContext;
use wire_weaver::by_path::decode_args;
use wire_weaver::prelude::derive_shrink_wrap;
use ww_gpio::IoPinEnabledEventsOwned;

/// The arguments of `event`, as a device reads them.
#[derive_shrink_wrap(owned)]
#[derive(Debug)]
struct EventArgsOwned {
    enabled: IoPinEnabledEventsOwned,
}

#[test]
fn a_recording_opens_the_edges_of_a_pin_both_ways() {
    let mock = MockPortwright::start();
    let found = block_on(device_streams(&*mock.api(), &CallContext::local())).expect("the mock describes itself");
    let edges = found
        .streams
        .iter()
        .find(|stream| stream.name == "gpio[0].pin[0].event")
        .expect("the pin sends its edges");
    assert_eq!(edges.blocked, None, "a recording can open it");
    let EventArgsOwned { enabled } = decode_args(&edges.arguments).expect("what `event` takes");
    assert!(enabled.rising, "rising edges come");
    assert!(enabled.falling, "falling edges come");
    assert!(enabled.custom.is_empty(), "no source of the device's own is asked for");
}

#[test]
fn a_stream_whose_arguments_are_a_choice_stays_blocked() {
    let mock = MockPortwright::start();
    let found = block_on(device_streams(&*mock.api(), &CallContext::local())).expect("the mock describes itself");
    let monitor = found
        .streams
        .iter()
        .find(|stream| stream.name == "uart[0].monitor")
        .expect("the port has a monitor");
    assert_eq!(monitor.blocked, Some(Blocked::Arguments));
    assert_eq!(monitor.arguments, Vec::<u8>::new());
}
