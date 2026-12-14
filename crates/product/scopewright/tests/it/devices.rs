//! The Devices page (DEV-1): the devices the hub finds, reached from the Session page, and one connected.

use crate::ui::app_on;
use egui_kittest::kittest::Queryable as _;
use scopewright::pages::Page;
use scopewright::session::Session;
use std::sync::Arc;
use sw_devices::FakeHub;
use sw_fake_device::FakePortwright;

/// A session whose hub finds one Portwright, serial 0A1B.
fn session() -> Session {
    let session = Session::new("roman", [1; 16]);
    let hub = FakeHub::new();
    hub.plug("portwright", "0A1B", Arc::new(FakePortwright::new()));
    session.commands().use_hub(Arc::new(hub));
    session
}

#[test]
fn connect_a_device_leads_to_the_device_list() {
    let mut h = app_on(session());
    h.get_by_label("Close").click();
    h.run_steps(4);
    h.get_by_label("Connect a device").click();
    h.run_steps(4);
    assert_eq!(h.state().page(), Page::Devices);
    h.get_by_label("Connect").click();
    h.run_steps(4);
    h.get_by_label("connected");
    h.snapshot_options("devices_connected", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_closed_device_list_opens_again() {
    let mut h = app_on(session());
    h.state_mut().show_page(Page::Devices);
    h.run_steps(4);
    h.get_by_label("Found (1)");
    h.get_by_label("Close").click();
    h.run_steps(4);
    h.get_by_label("The device list is closed");
    h.get_by_label("Open the device list").click();
    h.run_steps(4);
    h.get_by_label("Found (1)");
}

/// Open API on a device's card adds its generic view to the layout (DEV-5), and the app opens a tab for it.
#[test]
fn open_api_opens_a_tab_with_the_device_s_api() {
    let mut h = app_on(session());
    h.state_mut().show_page(Page::Devices);
    h.run_steps(4);
    h.get_by_label("Connect").click();
    h.run_steps(4);
    h.get_by_label("Open API").click();
    h.run_steps(8);
    h.get_by_label("portwright0 API");
    h.get_by_label("FakePortwrightApi");
    h.get_by_label("Call set_mode");
}
