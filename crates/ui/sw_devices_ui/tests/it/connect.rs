//! What Connect opens beside the connection: the dedicated view of the whole device, once, and none for a device whose
//! views each show a part of it.

use crate::{click, panel, plug, session_on};
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_commands::Commands;
use sw_devices::FakeHub;
use sw_fake_device::FakeMeter;
use sw_panels::{TraitName, WidgetKind};
use wire_weaver::CallContext;

/// The kind of the test's dedicated view of the whole metering device.
const METER_VIEW: &str = "whole-meter";

/// A widget that shows nothing.
#[derive(serde::Serialize, serde::Deserialize)]
struct WholeMeter;

#[typetag::serde]
impl ve_widget::Widget for WholeMeter {
    fn init(&mut self, _cx: &ve_widget::context::Context) {}

    fn base_title(&self) -> &'static str {
        "Whole meter"
    }

    fn ui(&mut self, _ui: &mut egui::Ui, _cx: &ve_widget::context::Context, _id: egui::Id) {}
}

inventory::submit!(WidgetKind {
    kind: METER_VIEW,
    about: "Nothing, for the whole metering device",
    traits: &[TraitName { krate: "sw_fake_device", name: "FakeMeterApi" }],
    spawn: |_| Box::new(WholeMeter),
});

/// The views of devices in the layout: the kind, the role and the path of each.
fn views(commands: &Commands) -> Vec<(String, String, String)> {
    let widgets = block_on(commands.caller().layouts().widgets(&CallContext::local())).expect("the layout");
    let of_device = |widget: sw_api::sw_api_types::WidgetRefOwned| {
        let on = sw_panels::device_source(widget.source.as_ref())?;
        Some((widget.kind.as_str().to_owned(), on.role.0.as_str().to_owned(), on.path.as_str().to_owned()))
    };
    widgets.into_inner().into_iter().filter_map(of_device).collect()
}

#[test]
fn connect_opens_the_view_of_the_whole_device_once() {
    let hub = Arc::new(FakeHub::new());
    hub.plug("meter", "0E3F", Arc::new(FakeMeter::new()));
    let commands = session_on(hub);
    commands.set_widget_kinds([METER_VIEW.to_owned()]);
    let mut h = panel(&commands);
    let whole = [(METER_VIEW.to_owned(), "meter0".to_owned(), String::new())];
    click(&mut h, "Connect");
    h.get_by_label("connected");
    assert_eq!(views(&commands), whole);

    click(&mut h, "Disconnect");
    click(&mut h, "Connect");
    h.get_by_label("connected");
    assert_eq!(views(&commands), whole, "the layout has it already");
}

#[test]
fn connect_opens_no_view_of_a_part() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let commands = session_on(hub);
    commands.set_widget_kinds([METER_VIEW.to_owned()]);
    let mut h = panel(&commands);
    click(&mut h, "Connect");
    h.get_by_label("connected");
    assert!(h.query_by_label_contains("failed").is_none());
    assert!(views(&commands).is_empty(), "each part has a button: {:?}", views(&commands));
}
