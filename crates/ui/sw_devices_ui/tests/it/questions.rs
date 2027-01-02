//! A command that takes a device from the recording of another project waits for the person's answer above the list (DEV-27).

use crate::{click, panel, plug, session_on};
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_capture_api::{RecordOntoOwned, RecordSpecOwned};
use sw_commands::Commands;
use sw_devices::FakeHub;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The role the fake hub names the first device by.
const ROLE: &str = "portwright0";

/// A project that records a stream of the device of [ROLE], and another one in front.
fn recorded_elsewhere() -> Commands {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let commands = session_on(hub);
    let (api, cx) = (commands.caller(), CallContext::local());
    let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
    block_on(api.hub().connect(&cx, role.clone())).expect("found");
    let source = SourceRefOwned {
        role,
        path: MaxLen::new("console[0].received".to_owned()).expect("short"),
    };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source]).expect("one source")),
        onto: RecordOntoOwned::Gathering,
    };
    let started = block_on(api.capture().record(&cx, spec)).expect("it records");
    assert!(started.refused.is_empty(), "the stream opens");
    let name = MaxLen::new("other".to_owned()).expect("short");
    block_on(api.session().new(&cx, name)).expect("room for one more");
    commands
}

#[test]
fn a_device_that_another_project_records_is_disconnected_only_after_a_yes() {
    let commands = recorded_elsewhere();
    let mut h = panel(&commands);
    click(&mut h, "Disconnect");
    h.run_steps(6);
    h.get_by_label_contains("Another project may record a device that this takes");
    h.get_by_label("connected");

    click(&mut h, "Cancel");
    h.run_steps(6);
    assert!(h.query_by_label("Send it").is_none(), "the question went");
    h.get_by_label("connected");

    click(&mut h, "Disconnect");
    h.run_steps(6);
    click(&mut h, "Send it");
    h.run_steps(6);
    assert!(h.query_by_label("connected").is_none(), "it is disconnected");
    assert!(h.query_by_label("Send it").is_none(), "one click asks once");
}

#[test]
fn a_device_that_nobody_records_is_disconnected_at_once() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub));
    click(&mut h, "Connect");
    click(&mut h, "Disconnect");
    assert!(h.query_by_label("Send it").is_none());
    assert!(h.query_by_label("connected").is_none(), "it is disconnected");
}
