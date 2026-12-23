//! Requests to the fake device by its role, through the gate.

use super::{ROLE, bench, model};
use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use sw_fake_device::{FakeError, Mode, THRESHOLD_MAX, TICKS};
use sw_tree::device::{self, Reached};
use sw_tree::value::{self, Style};
use sw_tree::{Device, DeviceError, Path};
use wire_weaver::by_path::{PathAnswer, PathOp};
use wire_weaver::call::CallError;

#[test]
fn the_slot_of_a_role_tells_whether_its_device_is_up() {
    let (api, _) = bench(false);
    assert!(matches!(block_on(device::reach(api.clone(), "nobody".to_owned())), Ok(Reached::Absent)));
    assert!(matches!(block_on(device::reach(api, ROLE.to_owned())), Ok(Reached::Absent)), "found, not connected");

    let (api, _) = bench(true);
    let Ok(Reached::Up { api: named, model: Some(model) }) = block_on(device::reach(api, ROLE.to_owned())) else {
        panic!("connected, with its model");
    };
    assert!(named.starts_with("sw_fake_device "), "{named}");
    assert_eq!(model.root.trait_name, "FakePortwrightApi");
}

#[test]
fn a_property_is_written_and_read_back_and_a_method_called() {
    let (api, device) = bench(true);
    let model = model();
    let threshold = Path::parse("bank[1].threshold", &model).expect("in the model");
    let item = model.get_item(&threshold.ids()).expect("in the model");
    let ww_self::ApiItemKindOwned::Property { ty, .. } = &item.kind else {
        panic!("a property");
    };
    let bytes = value::encode(&value::parse("700", ty, &model).expect("a u16"), ty, &model).expect("a u16");
    let wrote = block_on(device::request(api.clone(), ROLE.to_owned(), threshold.wire(), PathOp::Write(bytes)));
    assert!(wrote.is_ok(), "{wrote:?}");
    assert_eq!(device.bank_threshold(1), Some(700));
    let read = block_on(device::request(api.clone(), ROLE.to_owned(), threshold.wire(), PathOp::Read));
    let bytes = read.expect("readable").into_bytes().expect("a value");
    assert_eq!(value::show(&bytes, Some(ty), &model, Style::Rust).expect("a u16").text, "700");

    let indices = block_on(device::indices(api.clone(), ROLE.to_owned(), Path::root().item(1).wire()));
    assert_eq!(indices.expect("an array"), [0, 1]);
    let past = block_on(device::request(api.clone(), ROLE.to_owned(), vec![1, 5, 0], PathOp::Read));
    assert!(matches!(past, Err(DeviceError::Call(_))), "no bank 5");
    let unknown = block_on(device::request(api, "nobody".to_owned(), vec![3], PathOp::Read));
    assert!(matches!(unknown, Err(DeviceError::NoSlot(_))));
    assert_eq!(device.mode(), Mode::Off);
}

#[test]
fn a_stream_brings_its_items() {
    let (api, _) = bench(true);
    let opened = block_on(device::request(api, ROLE.to_owned(), vec![2], PathOp::Open(Vec::new())));
    let Ok(PathAnswer::Stream { items, .. }) = opened else {
        panic!("a stream: {opened:?}");
    };
    let items: Vec<_> = block_on(items.collect::<Vec<_>>());
    assert_eq!(items.len(), TICKS as usize);
    assert!(items.iter().all(Result::is_ok));
}

#[test]
fn a_device_that_does_not_tell_its_board_is_known_by_its_api() {
    let (api, _) = bench(true);
    let device = block_on(Device::reach(api, ROLE.to_owned())).expect("it answers").expect("it is connected");
    assert_eq!(block_on(device.kind()), device.api());
}

#[test]
fn a_refused_write_is_no_done_one() {
    let (api, device) = bench(true);
    let named = block_on(Device::reach(api, ROLE.to_owned())).expect("reads").expect("connected");
    let over = THRESHOLD_MAX + 1;

    let refused = block_on(named.write::<u16, FakeError>("bank[1].threshold", &over));
    assert!(matches!(refused, Err(CallError::Api(FakeError::OverThreshold))), "{refused:?}");
    let untyped = block_on(named.set("bank[1].threshold", &over)).expect_err("refused as well");
    assert!(untyped.to_string().contains("bank[1].threshold"), "{untyped}");
    assert_eq!(device.bank_threshold(1), Some(0), "nothing written");

    let done = block_on(named.write::<u16, FakeError>("bank[1].threshold", &THRESHOLD_MAX));
    assert!(done.is_ok(), "{done:?}");
    assert_eq!(device.bank_threshold(1), Some(THRESHOLD_MAX));
}
