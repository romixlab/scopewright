//! A slot of a device as the session mounts it (DEV-40): a request and a stream are for the module that was in it.

use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use sw_devices::SlotModule;
use sw_fake_device::{FakeBox, FakeModule};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, PathAnswer, PathOp};
use wire_weaver::call::{Error, ErrorKind, ItemStream};

/// The slot `hub` of a box as the session mounts it.
fn hub_of(device: &FakeBox) -> SlotModule {
    SlotModule::new(device.hub().clone())
}

/// The stream `beats` of `module`, which is in `slot`.
async fn beats(slot: &SlotModule, module: &FakeModule) -> ItemStream<Vec<u8>> {
    let answer = slot.request(&CallContext::local(), &[module.id("beats")], PathOp::Open(Vec::new())).await;
    match answer {
        Ok(PathAnswer::Stream { items, .. }) => items,
        Ok(_) => panic!("`beats` is a plain stream"),
        Err(error) => panic!("it opens: {error}"),
    }
}

/// The error that ends `items`, and that nothing comes after it.
async fn end(items: &mut ItemStream<Vec<u8>>) -> Error {
    let error = items.next().await.expect("the reason comes").expect_err("no item of another module");
    assert!(items.next().await.is_none(), "the reason is the last");
    error
}

#[test]
fn an_empty_slot_refuses_with_why() {
    let device = FakeBox::new();
    let answer = block_on(hub_of(&device).request(&CallContext::local(), &[0], PathOp::Read));
    let error = answer.err().expect("nothing answers");
    assert_eq!(error.kind(), ErrorKind::Unavailable);
    assert!(error.to_string().contains("nothing is loaded"), "{error}");
}

#[test]
fn a_stream_ends_with_why_when_its_module_is_taken_out() {
    let device = FakeBox::new();
    let slot = hub_of(&device);
    let cast = FakeModule::cast();
    device.hub().mount(cast.clone());
    block_on(async {
        let mut items = beats(&slot, &cast).await;
        items.next().await.expect("the count now").expect("no error");
        device.hub().unmount();
        let error = end(&mut items).await;
        assert!(error.to_string().contains("fake_cast 1.0.0 was taken out of its slot"), "{error}");
    });
}

#[test]
fn a_stream_never_goes_on_with_the_module_that_came() {
    let device = FakeBox::new();
    let slot = hub_of(&device);
    let (cast, tone) = (FakeModule::cast(), FakeModule::tone());
    device.hub().mount(cast.clone());
    block_on(async {
        let mut items = beats(&slot, &cast).await;
        items.next().await.expect("the count now").expect("no error");
        device.hub().mount(tone.clone());
        tone.beat(7);
        let error = end(&mut items).await;
        assert!(error.to_string().contains("was replaced by fake_cast 2.0.0"), "{error}");
    });
}
