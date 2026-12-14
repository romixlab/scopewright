//! The model against the fake Portwright's API: its buses are known by their trait, and a saved transaction sent as
//! its call does what it says on a chip.

use sw_fake_device::FakePortwright;
use sw_i2c::{Answered, BusCall, Method, bus_call, call, method_path, transcribe};
use sw_items::i2c::{I2cOutcomeOwned, I2cPartOwned};
use sw_library_api::{I2cTransactionKindOwned, I2cTransactionOwned};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathOp};
use ww_api::prelude::MaxLen;
use ww_i2c::I2cAddress;
use ww_si::{Bytes, Nanos};

/// The item id of `i2c[]` in the fake's root.
const I2C_ITEM: u32 = 5;

fn saved(addr: u8, kind: I2cTransactionKindOwned) -> I2cTransactionOwned {
    let addr = I2cAddress::seven(addr).expect("7-bit");
    I2cTransactionOwned { name: MaxLen::default(), addr, kind }
}

/// Sends `transaction` to bus `bus` of `fake` as its call; the answer's bytes, or the call's error text.
async fn send(fake: &FakePortwright, bus: u32, transaction: &I2cTransactionOwned) -> (Method, Vec<u8>, Result<Vec<u8>, String>) {
    let model = fake.api().expect("the fake has a model");
    let (method, args) = call(transaction).expect("a call");
    let path = method_path(&model, &[I2C_ITEM, bus], method).expect("an I2C bus");
    assert_eq!(bus_call(&model, &path), Some(BusCall { bus: format!("i2c[{bus}]"), method }));
    let answer = fake.request(&CallContext::local(), &path, PathOp::Call(args.clone())).await;
    let answer = answer.and_then(|answer| answer.into_bytes()).map_err(|e| e.to_string());
    (method, args, answer)
}

#[tokio::test]
async fn a_saved_write_read_reads_the_register_it_names() {
    let fake = FakePortwright::new();
    fake.i2cs()[1].add_chip(0x68, &[0x00, 0x11, 0x22, 0x33]);
    let write = saved(0x68, I2cTransactionKindOwned::Write { data: MaxLen::new(vec![0x02, 0xAB]).expect("short") });
    let (method, _, answer) = send(&fake, 1, &write).await;
    assert_eq!(sw_i2c::answer(method, &answer.expect("answered")).expect("an answer"), Ok(Vec::new()));
    assert_eq!(fake.i2cs()[1].registers(0x68), Some(vec![0x00, 0x11, 0xAB, 0x33]));

    let register = MaxLen::new(vec![0x01]).expect("short");
    let read = saved(0x68, I2cTransactionKindOwned::WriteRead { write: register, len: Bytes::new(2) });
    let (method, args, answer) = send(&fake, 1, &read).await;
    let bytes = answer.expect("answered");
    assert_eq!(sw_i2c::answer(method, &bytes).expect("an answer"), Ok(vec![0x11, 0xAB]));
    let item = transcribe(method, &args, &Answered::Bytes(&bytes), Nanos::new(0), Nanos::new(5)).expect("an item");
    assert_eq!(item.outcome, I2cOutcomeOwned::Done);
    let last = item.parts.last().expect("two parts");
    assert_eq!(
        last,
        &I2cPartOwned::Read {
            len: Bytes::new(2),
            data: MaxLen::new(vec![0x11, 0xAB]).expect("short")
        }
    );
}

#[tokio::test]
async fn a_chip_that_is_not_there_does_not_acknowledge_its_address() {
    let fake = FakePortwright::new();
    let read = saved(0x50, I2cTransactionKindOwned::Read { len: Bytes::new(1) });
    let (method, args, answer) = send(&fake, 0, &read).await;
    let bytes = answer.expect("answered");
    let item = transcribe(method, &args, &Answered::Bytes(&bytes), Nanos::new(0), Nanos::new(5)).expect("an item");
    assert_eq!(item.outcome, I2cOutcomeOwned::Nack { part: 0, byte: Some(0) });
}

#[test]
fn only_the_methods_of_an_i2c_bus_are_bus_calls() {
    let model = FakePortwright::new().api().expect("the fake has a model");
    assert_eq!(bus_call(&model, &sw_fake_device::vbus_cycle_path()), None);
    assert_eq!(method_path(&model, &[0], Method::Write), None, "the plug is no I2C bus");
    let scan = method_path(&model, &[I2C_ITEM, 0], Method::Write).map(|mut path| {
        path.pop();
        path.push(4);
        path
    });
    assert_eq!(bus_call(&model, &scan.expect("a bus")), None, "a scan moves no bytes");
}
