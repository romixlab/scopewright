//! `list` and `describe`: the app's commands and each mounted device's, from their models.

use crate::Bench;
use serde_json::{Value, json};
use std::sync::Arc;
use sw_fake_device::FakePortwright;

fn paths(page: &Value) -> Vec<&str> {
    page["commands"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|entry| entry["path"].as_str().expect("a path"))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn the_tools_carry_their_hints() {
    let bench = Bench::new().await;
    let tools = bench.client.peer().list_all_tools().await.expect("tools");
    let hint = |name: &str| {
        let tool = tools.iter().find(|tool| tool.name == name).expect("the tool is listed");
        let annotations = tool.annotations.as_ref().expect("annotated");
        (annotations.read_only_hint, annotations.destructive_hint)
    };
    assert_eq!(hint("guide"), (Some(true), Some(false)));
    assert_eq!(hint("list"), (Some(true), Some(false)));
    assert_eq!(hint("describe"), (Some(true), Some(false)));
    assert_eq!(hint("query"), (Some(true), Some(false)));
    assert_eq!(hint("execute"), (Some(false), Some(true)));
    assert_eq!(hint("batch"), (Some(false), Some(true)));
    assert_eq!(hint("follow"), (Some(true), Some(false)));
    assert_eq!(hint("send"), (Some(false), Some(true)));
}

#[tokio::test(start_paused = true)]
async fn list_names_the_app_commands_and_the_devices() {
    let bench = Bench::new().await;
    let page = bench.ok("list", json!({})).await;
    let all = paths(&page);
    assert!(all.contains(&"capture.items"), "app commands: {all:?}");
    assert!(all.contains(&"actors.me"), "app commands: {all:?}");
    let devices = bench.ok("list", json!({ "prefix": "devices.pw0" })).await;
    let entries = devices["commands"].as_array().expect("a list");
    let cycle = entries
        .iter()
        .find(|entry| entry["path"] == "devices.pw0.plug.vbus_cycle")
        .expect("the device's command");
    assert_eq!(cycle["effects"], json!(["actuate"]));
    assert_eq!(cycle["kind"], "method");
    assert!(paths(&devices).contains(&"devices.pw0"), "the device itself: {:?}", paths(&devices));
}

#[tokio::test(start_paused = true)]
async fn list_names_each_area_and_level_before_its_commands() {
    let bench = Bench::new().await;
    let page = bench.ok("list", json!({ "prefix": "session" })).await;
    let entries = page["commands"].as_array().expect("a list");
    let at = |path: &str| entries.iter().position(|entry| entry["path"] == path).unwrap_or_else(|| panic!("{path} listed"));
    for (area, command) in [
        ("session", "session.list"),
        ("session.tapes", "session.tapes.list"),
        ("session.analyses", "session.analyses.start"),
    ] {
        let entry = &entries[at(area)];
        assert_eq!(entry["kind"], "area", "{entry}");
        assert!(entry["summary"].as_str().is_some_and(|summary| !summary.is_empty()), "{entry}");
        assert!(entry.get("effects").is_none(), "an area runs nothing: {entry}");
        assert!(at(area) < at(command), "{area} comes before {command}");
    }
}

#[tokio::test(start_paused = true)]
async fn list_pages_with_after() {
    let bench = Bench::new().await;
    let whole = bench.ok("list", json!({})).await;
    let first = bench.ok("list", json!({ "limit": 3 })).await;
    assert_eq!(paths(&first), paths(&whole)[..3]);
    let second = bench.ok("list", json!({ "limit": 3, "after": first["next"] })).await;
    assert_eq!(paths(&second), paths(&whole)[3..6]);
}

/// command-api.md section 7, step 1.
#[tokio::test(start_paused = true)]
async fn describe_gives_the_schema_and_the_effects() {
    let bench = Bench::new().await;
    let described = bench.ok("describe", json!({ "path": "devices.pw0.plug.vbus_cycle" })).await;
    assert_eq!(described["effects"], json!(["actuate"]));
    assert_eq!(described["tool"], "execute");
    assert!(described["arguments"]["properties"]["off"].is_object(), "the argument's schema: {described}");
    assert!(described["result"].is_object(), "the result's schema: {described}");
    let read = bench.ok("describe", json!({ "path": "actors.me" })).await;
    assert_eq!(read["tool"], "query");
}

#[tokio::test(start_paused = true)]
async fn a_wrong_path_says_what_is_there() {
    let bench = Bench::new().await;
    let unknown = bench.error("describe", json!({ "path": "capture.nope" })).await;
    assert!(unknown.contains("capture.nope") && unknown.contains("items"), "{unknown}");
    let area = bench.error("describe", json!({ "path": "capture" })).await;
    assert!(area.contains("an area"), "{area}");
    let role = bench.error("describe", json!({ "path": "devices.PW-9.plug.vbus" })).await;
    assert!(role.contains("PW-9"), "{role}");
    let bad = bench.error("describe", json!({ "path": "capture..items" })).await;
    assert!(bad.contains("segment"), "{bad}");
}

#[tokio::test(start_paused = true)]
async fn a_part_without_a_definition_is_listed_with_why_it_is_closed() {
    let bench = Bench::new().await;
    let holed = FakePortwright::with_model(|model| sw_fake_device::leave_out(model, "plug"));
    bench.commands.mount("holed0", Arc::new(holed)).expect("holed0 is a role");
    let page = bench.ok("list", json!({ "prefix": "devices.holed0" })).await;
    let entries = page["commands"].as_array().expect("a list");
    let plug = entries.iter().find(|entry| entry["path"] == "devices.holed0.plug").expect("the part is named");
    assert!(plug["summary"].as_str().is_some_and(|text| text.contains("acme_api::PlugApi")), "{plug}");
    assert!(paths(&page).contains(&"devices.holed0.bank[i].threshold"), "the rest: {:?}", paths(&page));
    let refused = bench.error("describe", json!({ "path": "devices.holed0.plug.vbus_cycle" })).await;
    assert!(refused.contains("does not know the definition of acme_api::PlugApi"), "{refused}");
}
