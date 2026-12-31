//! The cards of the devices: what each tells, its names and its commands.

use crate::{click, disabled, panel, plug, read_again, session_on, type_in, value};
use egui::Key;
use egui_kittest::kittest::Queryable as _;
use std::sync::Arc;
use sw_api::sw_devices_api::{OlderSide, SpokenLayer, SpokenVersion};
use sw_devices::{FakeHub, FirmwareMismatch, MoveRefusal};
use sw_fake_device::FakePortwright;
use sw_module_menus::made;
use sw_panel_testkit::{shows, until};
use ww_version::WireVersion;

#[test]
fn a_device_shows_what_it_is_and_where_it_stands() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let h = panel(&session_on(hub));
    h.get_by_label("Found (1)");
    assert_eq!(value(&h, "Role of 0A1B"), "portwright0", "named as it arrived");
    for text in [
        "portwright",
        "0A1B",
        "found",
        "firmware not read",
        "portwright_api@0.1.0",
        "usb 3-1",
    ] {
        h.get_by_label(text);
    }
}

#[test]
fn the_person_finds_connects_and_disconnects_a_device() {
    let hub = Arc::new(FakeHub::new());
    let key = plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub.clone()));
    click(&mut h, "Identify");
    assert_eq!(hub.identified(), [key]);

    click(&mut h, "Connect");
    h.get_by_label("connected");
    h.get_by_label("direct");
    h.get_by_label("portwright 0.1.0 (0a1b2c3)");
    assert!(h.query_by_label("Connect").is_none(), "Disconnect is in its place");

    click(&mut h, "Disconnect");
    h.get_by_label("found");
    h.get_by_label("Connect");
}

#[test]
fn firmware_of_another_version_says_what_to_update_until_it_is() {
    let hub = Arc::new(FakeHub::new());
    let key = plug(&hub, "0A1B");
    plug(&hub, "0A1C");
    let mismatch = FirmwareMismatch {
        layer: SpokenLayer::Link,
        firmware: SpokenVersion::Generation { number: 1 },
        app: SpokenVersion::Generation { number: 2 },
        older: OlderSide::Firmware,
    };
    let told = mismatch.to_string();
    hub.set_mismatch(&key, Some(mismatch));
    let commands = session_on(hub.clone());
    let mut h = panel(&commands);
    assert!(h.query_by_label("versions differ").is_none(), "nothing is known before it is connected");
    h.get_all_by_label("Connect").next().expect("the first device's").click();
    h.run_steps(4);
    h.get_by_label("versions differ");
    h.get_by_label(&told);
    h.snapshot_options("versions_differ", &sw_ui_testkit::snapshot_options());

    let mut later = panel(&commands);
    later.get_by_label(&told);
    assert!(later.query_by_label_contains("failed").is_none(), "a panel opened later tells it all the same");
    hub.set_mismatch(&key, None);
    later.get_all_by_label("Connect").next().expect("it can be tried again").click();
    later.run_steps(4);
    later.get_by_label("connected");
    assert!(later.query_by_label("versions differ").is_none());
    assert!(later.query_by_label(&told).is_none());
}

#[test]
fn a_typed_role_and_label_are_set_with_enter() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub));
    type_in(&mut h, "Role of 0A1B", "dut", Key::Enter);
    assert_eq!(value(&h, "Role of 0A1B"), "dut");
    type_in(&mut h, "Label of 0A1B", "left bench", Key::Enter);
    assert_eq!(value(&h, "Label of 0A1B"), "left bench");
    assert!(h.query_by_label("Roles without a device").is_none(), "dut took the place of portwright0");
}

#[test]
fn escape_takes_a_typed_text_back() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub));
    type_in(&mut h, "Role of 0A1B", "dut", Key::Escape);
    assert_eq!(value(&h, "Role of 0A1B"), "portwright0");
}

#[test]
fn a_name_that_is_no_role_is_refused_with_the_reason() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub));
    type_in(&mut h, "Role of 0A1B", "left bench", Key::Enter);
    assert_eq!(value(&h, "Role of 0A1B"), "portwright0", "it keeps the role it has");
    assert!(h.query_by_label_contains("Naming 0A1B left bench failed").is_some());

    let long = "a".repeat(33);
    type_in(&mut h, "Role of 0A1B", &long, Key::Enter);
    assert!(h.query_by_label_contains("a role has at most 32 bytes").is_some());
}

#[test]
fn a_kept_role_waits_for_its_own_device() {
    let hub = Arc::new(FakeHub::new());
    let key = plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub.clone()));
    click(&mut h, "Keep role");
    hub.unplug(&key);
    plug(&hub, "0C2D");
    read_again(&mut h);
    assert_eq!(value(&h, "Role of 0C2D"), "portwright1", "portwright0 is kept for 0A1B");
    h.get_by_label("Roles without a device");
    h.get_by_label("waits for its own portwright");
    h.get_by_label("unplugged");
}

#[test]
fn a_role_without_a_device_is_removed_after_confirming() {
    let hub = Arc::new(FakeHub::new());
    let key = plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub.clone()));
    click(&mut h, "Keep role");
    hub.unplug(&key);
    read_again(&mut h);
    h.get_by_label("Roles without a device");

    click(&mut h, "Remove…");
    h.get_by_label("Cancel");
    click(&mut h, "Confirm remove");
    assert!(h.query_by_label("Roles without a device").is_none(), "the stale role is gone");
}

#[test]
fn cancel_leaves_the_role_in_place() {
    let hub = Arc::new(FakeHub::new());
    let key = plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub.clone()));
    click(&mut h, "Keep role");
    hub.unplug(&key);
    read_again(&mut h);

    click(&mut h, "Remove…");
    click(&mut h, "Cancel");
    h.get_by_label("Roles without a device");
    h.get_by_label("Remove…");
}

#[test]
fn a_device_without_a_role_says_what_it_needs() {
    let hub = Arc::new(FakeHub::new());
    hub.plug("", "0A1B", Arc::new(sw_fake_device::FakePortwright::new()));
    let h = panel(&session_on(hub));
    for label in ["Identify", "Connect", "Keep role"] {
        assert!(disabled(&h, label), "{label} goes by role");
    }
    h.get_by_label("Connect").hover();
    let mut h = h;
    h.run_steps(60);
    assert!(h.query_by_label_contains("This device has no role").is_some(), "the tooltip says why");
}

#[test]
fn a_device_is_named_from_the_short_name_its_api_declares() {
    let hub = Arc::new(FakeHub::new());
    hub.plug_named("portwright", Some("pw"), "0A1B", Arc::new(FakePortwright::new()));
    hub.plug_named("portwright", Some("pw"), "0C2D", Arc::new(FakePortwright::new()));
    let h = panel(&session_on(hub));
    assert_eq!(value(&h, "Role of 0A1B"), "pw0");
    assert_eq!(value(&h, "Role of 0C2D"), "pw1");
}

#[test]
fn a_connected_device_moves_into_the_hub_and_back() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub));
    assert!(disabled(&h, "Move to hub"), "only a connected device moves");
    click(&mut h, "Connect");
    h.get_by_label("direct");
    click(&mut h, "Move to hub");
    h.get_by_label("through the hub");
    click(&mut h, "Move direct");
    h.get_by_label("direct");
}

#[test]
fn a_refused_move_names_the_programs_that_use_the_device() {
    let hub = Arc::new(FakeHub::new());
    let key = plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub.clone()));
    click(&mut h, "Connect");
    hub.refuse_moves(&key, Some((MoveRefusal::InUse, "ww monitor (pid 4242)")));
    click(&mut h, "Move to hub");
    let said = "Move to hub portwright0 failed: other programs use the device through the hub: ww monitor (pid 4242)";
    assert!(h.query_by_label_contains(said).is_some(), "the error names them");
    h.get_by_label("direct");
}

#[test]
fn the_panel_snapshot() {
    let hub = Arc::new(FakeHub::new());
    hub.plug_named("portwright", Some("pw"), "0A1B", Arc::new(FakePortwright::new()));
    let held = plug(&hub, "0C2D");
    let gone = plug(&hub, "0E3F");
    let mut h = panel(&session_on(hub.clone()));
    h.get_all_by_label("Connect").next().expect("the first device").click();
    // the session works on threads of its own
    until(&mut h, "the device to be connected", |h| shows(h, "portwright 0.1.0 (0a1b2c3)"));
    h.get_all_by_label("Move to hub").next().expect("the first device").click();
    until(&mut h, "the move", |h| shows(h, "through the hub"));
    type_in(&mut h, "Label of 0A1B", "left bench", Key::Enter);
    hub.hold(&held, "ww monitor");
    hub.unplug(&gone);
    until(&mut h, "every card", |h| {
        ["left bench", "no protection declared", "held by ww monitor", "unplugged"]
            .iter()
            .all(|text| shows(h, text))
            // the last command was answered
            && !shows(h, "working")
    });
    read_again(&mut h);
    h.snapshot_options("devices", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_view_the_firmware_leaves_out_has_its_button_off() {
    let hub = Arc::new(FakeHub::new());
    hub.plug_named("portwright", Some("pw"), "0A1B", Arc::new(FakePortwright::new()));
    let mut h = panel(&session_on(hub));
    assert!(!disabled(&h, "Firmware"), "not known before it is connected");
    click(&mut h, "Connect");
    read_again(&mut h);
    assert!(disabled(&h, "Firmware"), "the fake dongle has no such trait");
    h.get_by_label("Firmware").hover();
    h.run_steps(60);
    assert!(h.query_by_label_contains("its firmware leaves it out").is_some(), "the tooltip says why");
}

#[test]
fn open_api_adds_the_devices_generic_view_to_the_layout() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let commands = session_on(hub);
    commands.set_widget_kinds([sw_panels::DEVICE_API.to_owned()]);
    let mut h = panel(&commands);
    click(&mut h, "Open API");
    let api = commands.caller();
    let widgets = futures_lite::future::block_on(api.layouts().widgets(&wire_weaver::CallContext::local())).expect("read");
    let opened: Vec<_> = widgets
        .into_inner()
        .into_iter()
        .map(|widget| {
            (
                widget.kind.as_str().to_owned(),
                sw_panels::device_source(widget.source.as_ref()).map(|source| source.role.0.as_str().to_owned()),
            )
        })
        .collect();
    assert_eq!(opened, [(sw_panels::DEVICE_API.to_owned(), Some("portwright0".to_owned()))]);
}

/// A page's device tells no serial number; what follows the product is not drawn over it (P2482#24dec-1354).
#[test]
fn a_device_without_a_serial_number_keeps_its_texts_apart() {
    let hub = Arc::new(FakeHub::new());
    hub.plug("numbers", "", Arc::new(FakePortwright::new()));
    let h = panel(&session_on(hub));
    let (product, firmware) = (h.get_by_label("numbers").rect(), h.get_by_label("firmware not read").rect());
    assert!(product.right() <= firmware.left(), "{product:?} {firmware:?}");
}

#[test]
fn a_problem_told_from_outside_shows_whole_until_a_command_succeeds() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let mut h = panel(&session_on(hub));
    let why = "The page's device did not open: ".to_owned() + &"a long reason, ".repeat(20);
    sw_devices_ui::show_problem(&h.ctx, why.clone());
    h.run_steps(2);
    let shown = h.get_by_label(&why).rect();
    assert!(h.ctx.content_rect().contains_rect(shown), "wrapped, not cut: {shown:?}");
    click(&mut h, "Identify");
    assert!(h.query_by_label(&why).is_none());
}

/// No work of a module takes a device yet, so its entries stand there with the reason.
#[test]
fn a_device_shows_the_entries_of_modules_for_its_api() {
    let hub = Arc::new(FakeHub::new());
    plug(&hub, "0A1B");
    let commands = session_on(hub);
    let on = |api: &str| made::PlaceOwned::Device { api: api.to_owned(), wire: WireVersion::new(0, 1) };
    let entries = vec![
        made::entry("probe", vec![on("portwright_api")], made::a_step()),
        made::entry("other", vec![on("other_api")], made::a_step()),
    ];
    commands.use_modules(made::with(entries));
    let mut h = panel(&commands);
    assert!(h.query_by_label("Modules").is_none(), "nothing without an entry");
    h.state_mut().offer(commands.module_entries());
    h.run_steps(2);
    click(&mut h, "Modules");
    click(&mut h, made::TITLE);
    assert!(disabled(&h, "Do probe") && h.query_by_label("Do other").is_none());
}
