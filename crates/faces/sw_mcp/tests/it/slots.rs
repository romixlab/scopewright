//! A mount slot of a device (DEV-40): listed, described and called by its path, and named when it is empty.

use crate::Bench;
use serde_json::{Value, json};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_devices_api::Hub as _;
use sw_api_types::RoleOwned;
use sw_devices::FakeHub;
use sw_fake_device::{FakeBox, FakeModule};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// A box connected as `box0`, its slots empty.
async fn boxed(bench: &Bench) -> Arc<FakeBox> {
    let hub = Arc::new(FakeHub::new());
    bench.commands.use_hub(hub.clone());
    let device = Arc::new(FakeBox::new());
    let key = hub.plug("box", "B1", device.clone());
    for (path, slot) in device.slots() {
        hub.fill_slot(&key, &path, slot);
    }
    let role = RoleOwned(MaxLen::new("box0".to_owned()).expect("short"));
    bench.served.hub().connect(&CallContext::local(), role).await.expect("found");
    device
}

/// The entry `path` of what `list` answers for the box.
async fn listed(bench: &Bench, path: &str) -> Option<Value> {
    let page = bench.ok("list", json!({ "prefix": "devices.box0" })).await;
    let entries = page["commands"].as_array().expect("a list");
    entries.iter().find(|entry| entry["path"] == path).cloned()
}

#[tokio::test(start_paused = true)]
async fn a_module_is_listed_described_and_called_by_its_path() {
    let bench = Bench::new().await;
    let device = boxed(&bench).await;
    let cast = FakeModule::cast();
    device.hub().mount(cast.clone());
    assert_eq!(listed(&bench, "devices.box0.hub").await.expect("the slot")["kind"], "slot");
    let play = listed(&bench, "devices.box0.hub.play").await.expect("its command");
    assert_eq!(play["effects"], json!(["edit"]));
    bench.ok("describe", json!({ "path": "devices.box0.hub.play" })).await;
    bench.ok("execute", json!({ "path": "devices.box0.hub.play", "args": { "title": 3 } })).await;
    assert_eq!(cast.played(), Some(3));

    device.hub().mount(FakeModule::tone());
    assert!(listed(&bench, "devices.box0.hub.play").await.is_none(), "it went with its module");
    assert!(listed(&bench, "devices.box0.hub.tone").await.is_some());
}

#[tokio::test(start_paused = true)]
async fn an_empty_slot_and_an_unknown_one_say_so() {
    let bench = Bench::new().await;
    let _device = boxed(&bench).await;
    let empty = listed(&bench, "devices.box0.ext.left").await.expect("an empty slot is listed");
    assert_eq!(empty["kind"], "slot");
    assert!(empty["summary"].as_str().is_some_and(|text| text.contains("nothing loaded")), "{empty}");
    let refused = bench.error("describe", json!({ "path": "devices.box0.ext.left.gain" })).await;
    assert!(refused.contains("nothing is loaded in the slot `box0.ext.left`"), "{refused}");
    let unknown = bench.error("describe", json!({ "path": "devices.box0.ext.middle.gain" })).await;
    assert!(unknown.contains("no device has a slot `box0.ext.middle`"), "{unknown}");
}
