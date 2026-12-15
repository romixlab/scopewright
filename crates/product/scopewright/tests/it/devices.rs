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

/// The open device lists of the Devices page.
fn device_lists(h: &egui_kittest::Harness<'_, scopewright::App>) -> usize {
    h.state()
        .shell()
        .page_widgets(Page::Devices.key())
        .filter(|w| sw_devices_ui::is_devices(*w))
        .count()
}

/// The Devices page always holds the device list: a close opens it again, never an empty page.
#[test]
fn a_closed_device_list_opens_again() {
    let mut h = app_on(session());
    h.state_mut().show_page(Page::Devices);
    h.run_steps(4);
    h.get_by_label("Found (1)");
    h.get_by_label("Close").click();
    h.run_steps(4);
    h.get_by_label("Found (1)");
    assert_eq!(device_lists(&h), 1);
}

/// The list follows the hub with no click: a device plugged in shows, one unplugged says so (DEV-12).
#[test]
fn the_device_list_follows_the_hub() {
    let session = Session::new("roman", [1; 16]);
    let hub = Arc::new(FakeHub::new());
    session.commands().use_hub(hub.clone());
    let mut h = app_on(session);
    h.state_mut().show_page(Page::Devices);
    h.run_steps(4);
    h.get_by_label("No device found");
    let key = hub.plug("portwright", "0A1B", Arc::new(FakePortwright::new()));
    h.run_steps(2);
    h.get_by_label("Found (1)");
    assert!(h.query_by_label("unplugged").is_none());
    hub.unplug(&key);
    h.run_steps(2);
    h.get_by_label("unplugged");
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
