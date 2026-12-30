//! The API loaded in a mount slot of a device, through the gate (DEV-40): reached by its path as the device's own, with
//! the same permissions, and nothing let run on one module ever reaches the next.

use crate::Bench;
use crate::hub::role;
use futures_lite::StreamExt as _;
use std::sync::Arc;
use sw_actors_api::{Actors as _, ActorsError};
use sw_api::Scopewright as _;
use sw_api_types::AnswerOwned;
use sw_devices_api::Hub as _;
use sw_fake_box::{FakeBox, FakeModule};
use tokio::task::JoinHandle;
use wire_weaver::CallContext;
use wire_weaver::by_path::PathAnswer;
use wire_weaver::call::{CallError, Error, ErrorKind};
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::{ApiTag, MountNameOwned};
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};

/// The role the hub names the box by.
pub(crate) const ROLE: &str = "box0";

/// The bench with a box connected under [ROLE], its slots empty.
pub(crate) async fn boxed() -> (Bench, Arc<FakeBox>) {
    let bench = Bench::new();
    let device = Arc::new(FakeBox::new());
    let key = bench.hub.plug("box", "B1", device.clone());
    for (path, slot) in device.slots() {
        bench.hub.fill_slot(&key, &path, slot);
    }
    bench.served.hub().connect(&Bench::person(), role(ROLE)).await.expect("found");
    (bench, device)
}

/// The index of `entry` among the devices; `None` for one never mounted.
async fn index_of(bench: &Bench, entry: &str) -> Option<u32> {
    let named = MountNameOwned(MaxLen::new(entry.to_owned()).expect("short"));
    bench.served.devices_index_of(&Bench::person(), named).await.expect("readable")
}

/// The tag of the API of `backend`, which a request built from its model carries.
fn tag_of(backend: &dyn MountBackend) -> Option<ApiTag> {
    backend.api_tag()
}

/// Calls `name` of `module` in the slot `hub` with `cx`, on its own task.
async fn calls(bench: &Bench, cx: CallContext, module: &FakeModule, name: &str) -> JoinHandle<Result<Vec<u8>, Error>> {
    let index = index_of(bench, "box0.hub").await.expect("the slot is served");
    let (served, path) = (bench.served.clone(), [module.id(name)]);
    let tag = tag_of(module).expect("a module's API has a hash");
    tokio::spawn(async move {
        let slot = served.devices(&cx, index).await?.for_tag(tag);
        slot.call(&cx, &path, Vec::new()).await
    })
}

/// Why `call` was not let run.
async fn denied(call: JoinHandle<Result<Vec<u8>, Error>>) -> String {
    let error = call.await.expect("the task ends").expect_err("it does not run");
    assert_eq!(error.kind(), ErrorKind::Denied, "{error}");
    error.to_string()
}

#[tokio::test(start_paused = true)]
async fn each_slot_is_served_beside_its_device() {
    let (bench, device) = boxed().await;
    for entry in ["box0", "box0.hub", "box0.ext.left", "box0.ext.right"] {
        assert!(index_of(&bench, entry).await.is_some(), "{entry}");
    }
    let cast = FakeModule::cast();
    device.ext()[1].mount(cast.clone());
    let cx = Bench::agent();
    let index = index_of(&bench, "box0.ext.right").await.expect("served");
    let slot = bench.served.devices(&cx, index).await.expect("reached").for_tag(tag_of(&*cast).expect("a hash"));
    let gain = 7_u16.to_ww_bytes_owned().expect("a number serializes");
    drop(slot.write(&cx, &[cast.id("gain")], gain.clone()).await.expect("an edit, not asked"));
    assert_eq!(slot.read(&cx, &[cast.id("gain")]).await.expect("read"), gain);
    assert_eq!(cast.value(), 7);
}

#[tokio::test(start_paused = true)]
async fn an_empty_slot_answers_that_nothing_is_loaded() {
    let (bench, _device) = boxed().await;
    let cx = Bench::person();
    let index = index_of(&bench, "box0.hub").await.expect("served");
    let slot = bench.served.devices(&cx, index).await.expect("the slot is there");
    assert!(slot.api(&cx).await.expect("it answers").is_none());
    let error = slot.read(&cx, &[0]).await.expect_err("nothing to read");
    assert_eq!(error.kind(), ErrorKind::Unavailable, "{error}");
}

#[tokio::test(start_paused = true)]
async fn an_agents_call_that_loses_something_asks_for_a_module_too() {
    let (bench, device) = boxed().await;
    let cast = FakeModule::cast();
    device.hub().mount(cast.clone());
    let call = calls(&bench, Bench::agent(), &cast, "erase").await;
    let approval = bench.pending().await.remove(0);
    assert_eq!(approval.path.as_str(), "devices.box0.hub.erase");
    assert!(!cast.is_erased(), "held");
    bench.approve_next().await;
    call.await.expect("the task ends").expect("approved");
    assert!(cast.is_erased());
}

#[tokio::test(start_paused = true)]
async fn a_call_approved_for_one_module_never_runs_on_the_next() {
    let (bench, device) = boxed().await;
    let (cast, next) = (FakeModule::cast(), FakeModule::tone());
    assert_eq!(cast.id("erase"), next.id("wipe"), "the call would fit the next one");
    device.hub().mount(cast.clone());
    let call = calls(&bench, Bench::agent(), &cast, "erase").await;
    let approval = bench.pending().await.remove(0);
    device.hub().mount(next.clone());
    // the person may answer before or after the question is withdrawn: neither lets it run
    let answered = bench.served.actors().answer(&Bench::person(), approval.id, AnswerOwned::Once).await;
    assert!(matches!(answered, Ok(_) | Err(CallError::Api(ActorsError::NotPending))), "{answered:?}");
    let why = denied(call).await;
    assert!(why.contains("another module"), "{why}");
    assert!(!cast.is_erased() && !next.is_erased());
}

#[tokio::test(start_paused = true)]
async fn a_stream_ends_with_why_when_its_module_goes() {
    let (bench, device) = boxed().await;
    let cast = FakeModule::cast();
    device.hub().mount(cast.clone());
    let cx = Bench::person();
    let index = index_of(&bench, "box0.hub").await.expect("served");
    let slot = bench.served.devices(&cx, index).await.expect("reached").for_tag(tag_of(&*cast).expect("a hash"));
    let PathAnswer::Stream { mut items, .. } = slot.open(&cx, &[cast.id("beats")], Vec::new()).await.expect("it opens") else {
        panic!("`beats` is a plain stream")
    };
    items.next().await.expect("the count now").expect("no error");
    device.hub().unmount();
    let error = items.next().await.expect("the reason comes").expect_err("no item");
    assert!(error.to_string().contains("fake_cast 1.0.0 was taken out"), "{error}");
}

#[tokio::test(start_paused = true)]
async fn the_slots_go_with_their_device() {
    let (bench, device) = boxed().await;
    let cast = FakeModule::cast();
    device.hub().mount(cast.clone());
    let cx = Bench::person();
    let index = index_of(&bench, "box0.hub").await.expect("served");
    let slot = bench.served.devices(&cx, index).await.expect("reached").for_tag(tag_of(&*cast).expect("a hash"));
    slot.read(&cx, &[cast.id("gain")]).await.expect("read");
    bench.served.hub().disconnect(&cx, role(ROLE)).await.expect("connected");
    slot.read(&cx, &[cast.id("gain")]).await.expect_err("the device went");
}
