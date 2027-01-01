//! The Devices page (DEV-1): the devices the hub finds, reached from the empty timeline, and one connected.

use crate::settled::TestSession;
use crate::ui::app_on;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use scopewright::pages::Page;
use scopewright::session::Session;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::Actors as _;
use sw_api::sw_api_types::{SessionTime, TimeRange};
use sw_api::sw_layouts_api::Layouts as _;
use sw_devices::FakeHub;
use sw_fake_device::FakePortwright;
use sw_hub_testkit::{NetworkDevice, OldNetworkDevice};
use sw_panel_testkit::Bench;
use wire_weaver::CallContext;
use ww_si::Nanos;

/// A session whose hub finds one Portwright, serial 0A1B.
fn session() -> TestSession {
    session_of(FakePortwright::new())
}

/// A session whose hub finds `portwright` alone, serial 0A1B.
fn session_of(portwright: FakePortwright) -> TestSession {
    let session = TestSession::new("roman", [1; 16]);
    let hub = FakeHub::new();
    hub.plug("portwright", "0A1B", Arc::new(portwright));
    session.commands().use_hub(Arc::new(hub));
    session
}

#[test]
fn connect_a_device_leads_to_the_device_list() {
    let portwright = FakePortwright::new();
    // a stream that ends and opens again has a rate that depends on the time it took
    portwright.ticks().refuse();
    let mut h = app_on(session_of(portwright));
    h.get_by_label("Connect a device").click();
    h.run_steps(4);
    assert_eq!(h.state().app().page(), Page::Devices);
    h.get_by_label("Connect").click();
    h.run_steps(4);
    h.get_by_label("connected");
    crate::ui::record_button(&h).click();
    // the sources come from the device's description, a few frames after it connects
    crate::keep::until(&mut h, "the device's sources listed", |h| {
        h.query_by_label("Record portwright0 plug.current").is_some()
    });
    // the panel listens to every input; five of the fake's streams give nothing
    crate::keep::until(&mut h, "the inputs listened to", |h| {
        h.query_all_by_label("live").count() == 10 && h.query_all_by_label("not listening").count() == 5
    });
    // a rate is told once it was measured over a while
    crate::keep::until(&mut h, "the rates measured", |h| h.query_all_by_label("0 /s").count() == 9);
    crate::picture::picture(&mut h, "devices_connected");
}

/// Once a device is connected, the start page names it and offers what to do with it, not to connect one
/// (P2482#24dec-1354c).
#[test]
fn the_start_page_names_the_connected_device_and_offers_the_next_step() {
    let mut h = app_on(session());
    h.state_mut().app_mut().show_page(Page::Devices);
    h.run_steps(4);
    h.get_by_label("Connect").click();
    h.run_steps(4);
    h.state_mut().app_mut().show_page(Page::Timeline);
    crate::keep::until(&mut h, "the device on the start page", |h| h.query_by_label("Open portwright0").is_some());
    assert!(h.query_by_label("Connect a device").is_none());
    h.get_by_label_contains("portwright0 (portwright) is connected.");
    crate::picture::picture(&mut h, "start_connected");

    h.get_by_label("Record an input").click();
    crate::keep::until(&mut h, "the device's inputs listed", |h| {
        h.query_by_label("Record portwright0 plug.current").is_some()
    });
    h.get_by_label("Open portwright0").click();
    crate::keep::until(&mut h, "the device's API view", |h| h.query_by_label_contains("FakePortwrightApi").is_some());
}

/// Every view button of a dongle opens its view on the place of the API that has the view's trait
/// (P2482#26dec-2341).
#[test]
fn each_view_button_of_a_dongle_opens_its_view() {
    let dongle = Bench::start();
    let views: Vec<_> = sw_panels::views_of_crate("portwright_api").map(|view| (view.kind, view.title())).collect();
    assert!(views.len() >= 7, "the app links the dongle's panels: {views:?}");
    for (kind, title) in views {
        // an app for each: an opened view stands in front of the list
        let session = TestSession::new("roman", [1; 16]);
        let hub = FakeHub::new();
        hub.plug("portwright", "0A1B", dongle.mock.api());
        session.commands().use_hub(Arc::new(hub));
        let mut h = app_on(session.clone());
        h.state_mut().app_mut().show_page(Page::Devices);
        crate::keep::until(&mut h, "the button of the view", |h| h.query_by_role_and_label(Role::Button, title).is_some());
        h.get_by_role_and_label(Role::Button, title).click();
        crate::keep::until(&mut h, "the view", |_| path_of(&session, kind).is_some());
        let wanted = match kind {
            "portwright-info" => "device",
            "device-firmware" => "device.dfu",
            "portwright-power" => "plug",
            "portwright-pins" => "sbu",
            "portwright-inputs" => "inputs",
            "portwright-meter" => "meter",
            "portwright-pd" => "plug.pd",
            "portwright-settings" => "device.settings",
            other => panic!("where does {other} open?"),
        };
        assert_eq!(path_of(&session, kind).as_deref(), Some(wanted), "{kind}");
    }
}

/// Each panel of a dongle shows a part of it, so Connect opens none (P2482#26dec-2341).
#[test]
fn connect_opens_no_panel_of_a_dongle() {
    let dongle = Bench::start();
    let session = TestSession::new("roman", [1; 16]);
    let hub = FakeHub::new();
    hub.plug("portwright", "0A1B", dongle.mock.api());
    session.commands().use_hub(Arc::new(hub));
    let mut h = app_on(session.clone());
    h.state_mut().app_mut().show_page(Page::Devices);
    crate::keep::until(&mut h, "the button that connects", |h| h.query_by_label("Connect").is_some());
    h.get_by_label("Connect").click();
    crate::keep::until(&mut h, "it is connected and the command ended", |h| {
        h.query_by_label("Disconnect").is_some() && h.query_by_label("working…").is_none()
    });
    for view in sw_panels::views_of_crate("portwright_api") {
        assert_eq!(path_of(&session, view.kind), None, "{}", view.kind);
    }
}

/// The path the open view of `kind` shows on `portwright0`; `None` while none is open.
fn path_of(session: &Session, kind: &str) -> Option<String> {
    let widgets = block_on(session.served().layouts().widgets(&CallContext::local()))
        .expect("the layout")
        .into_inner();
    let widget = widgets.iter().find(|widget| widget.kind.as_str() == kind)?;
    let on = sw_panels::device_source(widget.source.as_ref()).expect("a view of a device");
    assert_eq!(on.role.0.as_str(), "portwright0");
    Some(on.path.as_str().to_owned())
}

/// A board accepts its own page alone, so its page offers no other device (P2482#24dec-1354c).
#[test]
fn a_boards_own_page_offers_no_other_device() {
    let mut h = app_on(TestSession::new("roman", [1; 16]));
    let ctx = h.ctx.clone();
    h.state().app().keep_to_page_device(&ctx);
    h.run_steps(4);
    assert!(h.query_by_label("Connect a device").is_none());
    h.get_by_label("Connect this board").click();
    h.run_steps(4);
    assert_eq!(h.state().app().page(), Page::Devices);
}

/// The open device lists of the Devices page.
fn device_lists(h: &egui_kittest::Harness<'_, crate::ui::Settled>) -> usize {
    h.state()
        .app()
        .shell()
        .page_widgets(Page::Devices.key())
        .filter(|w| sw_devices_ui::is_devices(*w))
        .count()
}

/// The Devices page always holds the device list: a close opens it again, never an empty page.
#[test]
fn a_closed_device_list_opens_again() {
    let mut h = app_on(session());
    h.state_mut().app_mut().show_page(Page::Devices);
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
    let session = TestSession::new("roman", [1; 16]);
    let hub = Arc::new(FakeHub::new());
    session.commands().use_hub(hub.clone());
    let mut h = app_on(session);
    h.state_mut().app_mut().show_page(Page::Devices);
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
    h.state_mut().app_mut().show_page(Page::Devices);
    h.run_steps(4);
    h.get_by_label("Connect").click();
    h.run_steps(4);
    h.get_by_label("Open API").click();
    h.run_steps(8);
    h.get_by_label("portwright0 API");
    h.get_by_label("FakePortwrightApi");
    h.get_by_label("Call set_mode");
}

/// Open API on a device not yet connected connects it itself, as Reconnect would, and shows its API with no
/// "No device connected" step in between (DEV-17).
#[test]
fn open_api_connects_an_unconnected_device() {
    let mut h = app_on(session());
    h.state_mut().app_mut().show_page(Page::Devices);
    h.run_steps(4);
    h.get_by_label("Open API").click();
    h.run_steps(8);
    h.get_by_label("portwright0 API");
    h.get_by_label("FakePortwrightApi");
    h.get_by_label("Call set_mode");
    assert!(h.query_by_label("No device connected as portwright0, waiting").is_none());
}

/// The role of the first Portwright found.
const ROLE: &str = "portwright0";

/// Connects or disconnects the device of [ROLE] in `session`, as an agent or another window would.
fn connect(session: &Session, on: bool) {
    use sw_api::Scopewright as _;
    use sw_api::sw_devices_api::Hub as _;
    let (cx, hub) = (wire_weaver::CallContext::local(), session.served().hub());
    let role = sw_api::sw_api_types::RoleOwned(wire_weaver::ww_api::prelude::MaxLen::new(ROLE.to_owned()).expect("short"));
    let done = if on {
        block_on(hub.connect(&cx, role))
    } else {
        block_on(hub.disconnect(&cx, role))
    };
    done.expect("the role has a device");
}

/// The Device API view opened while its device is not connected waits for it, and opens it once it is (DEV-14).
#[test]
fn a_device_api_view_waits_for_its_device() {
    use sw_api::Scopewright as _;
    use sw_api::sw_layouts_api::Layouts as _;
    let session = session();
    let probe = session.clone();
    let mut h = app_on(session);
    let (cx, layouts) = (wire_weaver::CallContext::local(), probe.served().layouts());
    let kind = wire_weaver::ww_api::prelude::MaxLen::new(sw_panels::DEVICE_API.to_owned()).expect("short");
    let source = sw_api::sw_api_types::SourceRefOwned {
        role: sw_api::sw_api_types::RoleOwned(wire_weaver::ww_api::prelude::MaxLen::new(ROLE.to_owned()).expect("short")),
        path: wire_weaver::ww_api::prelude::MaxLen::new(String::new()).expect("short"),
    };
    block_on(layouts.open_widget(&cx, kind, Some(sw_api::sw_api_types::WidgetSourceOwned::Device(source)), None, None, None))
        .expect("a known kind");
    h.run_steps(8);
    h.get_by_label("portwright0 API");
    h.get_by_label("No device connected as portwright0, waiting");
    crate::picture::picture(&mut h, "device_api_waiting");

    connect(&probe, true);
    h.run_steps(6);
    h.get_by_label("FakePortwrightApi");
    connect(&probe, false);
    h.run_steps(6);
    h.get_by_label("No device connected as portwright0, waiting");
    connect(&probe, true);
    h.run_steps(6);
    h.get_by_label("FakePortwrightApi");
}

/// The Device API view of the connected Portwright, opened from its card.
fn device_api() -> egui_kittest::Harness<'static, crate::ui::Settled> {
    let mut h = app_on(session());
    h.state_mut().app_mut().show_page(Page::Devices);
    h.run_steps(4);
    h.get_by_label("Connect").click();
    h.run_steps(4);
    h.get_by_label("Open API").click();
    h.run_steps(8);
    h
}

/// After calls and reads, a sideways scroll to read their answers and Unroll, every row is in view and clickable
/// (DEV-15): the rows wrap at the view's width, so the view never scrolls sideways and strands its short rows.
#[test]
fn unroll_after_calls_leaves_every_row_in_view() {
    let mut h = device_api();
    crate::ui::open_inspector(&mut h);
    let root = h.get_by_label("FakePortwrightApi").rect();
    for asked in [
        "Read plug.vbus",
        "Read bank[0].threshold",
        "Call set_mode",
        "Call i2c[0].i2c_capabilities",
    ] {
        h.get_by_label(asked).click();
        h.step();
    }
    h.run_steps(4);
    let over = h.get_by_label("Call i2c[0].i2c_capabilities").rect().center();
    h.event(egui::Event::PointerMoved(over));
    let sideways = egui::vec2(-200.0, 0.0);
    h.event(egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Point,
        delta: sideways,
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
    });
    h.run_steps(4);
    assert_eq!(h.get_by_label("FakePortwrightApi").rect(), root, "the view does not scroll sideways");

    h.get_by_label("Unroll").click();
    h.run_steps(6);
    // The right panel starts where the view ends.
    let right = h.get_by_label("Inspector").rect().left();
    let last = h.get_by_label("Dedicated views of uart[1]");
    assert!(
        last.rect().left() >= root.left(),
        "the last trait is in view: {:?}, the view starts at {root:?}",
        last.rect()
    );
    assert!(last.rect().right() < right, "{:?} ends before the right panel at {right}", last.rect());
    last.scroll_to_me();
    h.run_steps(6);
    h.get_by_label("Dedicated views of uart[1]").click();
    h.run_steps(4);
    h.get_by_label("Open dedicated view");
    crate::picture::picture(&mut h, "device_api_unrolled");
}

/// Try the demo plugs a pretend Portwright in, connected and named a demo, beside a real one left alone (PLAT-10).
#[test]
fn the_demo_comes_with_a_dongle_that_says_so() {
    let session = TestSession::new("roman", [1; 16]);
    let hub = FakeHub::new();
    hub.plug("portwright", "0A1B", Arc::new(FakePortwright::new()));
    let port = sw_devices::DemoPort::new(Arc::new(hub), Arc::new(sw_demo_dongle::DemoPortwright));
    session.commands().use_hub(Arc::new(port));
    let asked = session.clone();
    let mut h = app_on(session);
    h.get_by_label("Try the demo").click();
    crate::open::until(&mut h, "the demo's tapes", |h| h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_none());
    h.state_mut().app_mut().show_page(Page::Devices);
    let connected = |h: &egui_kittest::Harness<'static, crate::ui::Settled>| h.query_by_label("connected").is_some();
    crate::open::until_or_tell(&mut h, "the demo's dongle connected", connected, || {
        let all = TimeRange::new(SessionTime::new(Nanos::new(0)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
        let acts = block_on(asked.served().actors().acts(&CallContext::local(), all, None, 200));
        format!("what was asked, `session.demo` too, and how it ended: {acts:#?}")
    });
    h.get_by_label("Found (2)");
    assert!(h.query_all_by_label(sw_demo_dongle::PRODUCT).next().is_some(), "the list calls it a demo");
    assert!(h.query_all_by_label("Connect").next().is_some(), "the real one is not connected for it");
}

/// The device a browser page is about opens in its view as the app starts, and no demo loop plays beside it (PLAT-6).
#[test]
fn the_device_a_page_is_about_opens_as_the_app_starts() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("a runtime");
    let (told, url) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
        tokio::task::LocalSet::new().block_on(&runtime, async {
            let device = NetworkDevice::with_a_hole();
            told.send(device.url()).expect("the test waits for it");
            std::future::pending::<()>().await;
        });
    });
    let url = url.recv().expect("the device started");
    let mut h = app_on(TestSession::new("roman", [1; 16]).without_sound_cards());
    let (ctx, handle) = (h.ctx.clone(), runtime.handle().clone());
    let opened = Rc::new(RefCell::new(None));
    let hears = Rc::clone(&opened);
    let spawn = Arc::new(move |work| drop(handle.spawn(work)));
    h.state_mut().app_mut().open_device_at(&ctx, &url, spawn, move |told| {
        *hears.borrow_mut() = Some(told.map_err(str::to_owned));
    });
    crate::keep::until(&mut h, "an answer about the device", |_| opened.borrow().is_some());
    assert_eq!(*opened.borrow(), Some(Ok(())));
    crate::keep::until(&mut h, "the device's view", |h| h.query_by_label_contains("HubTestDevice").is_some());
    assert!(h.query_by_label("Demo playing").is_none());
    crate::ui::record_button(&h).click();
    crate::keep::until(&mut h, "the device's sources listed", |h| {
        h.query_all_by_label_contains("Record b900c level").next().is_some()
    });
    // Its drawer comes by name alone, and no snapshot of the app has the definition.
    crate::keep::until(&mut h, "the part it cannot open", |h| h.query_by_label("closed: not known to this app").is_some());
    crate::picture::picture(&mut h, "device_with_a_hole");
}

/// A page's device with older firmware is shown on the Devices page with what to do, and connects there once its
/// firmware was updated, without a reload (DEV-36).
#[test]
fn a_page_whose_device_has_older_firmware_says_so_and_tries_again() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("a runtime");
    let (told, url) = std::sync::mpsc::channel();
    let (update, updated) = tokio::sync::oneshot::channel::<()>();
    let (done, is_updated) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
        tokio::task::LocalSet::new().block_on(&runtime, async {
            let old = OldNetworkDevice::start();
            told.send(old.url()).expect("the test waits for it");
            updated.await.expect("the test updates it");
            let _device = old.update().await;
            done.send(()).expect("the test waits for it");
            std::future::pending::<()>().await;
        });
    });
    let url = url.recv().expect("the device started");
    let mut h = app_on(TestSession::new("roman", [1; 16]).without_sound_cards());
    let (ctx, handle) = (h.ctx.clone(), runtime.handle().clone());
    let opened = Rc::new(RefCell::new(None));
    let hears = Rc::clone(&opened);
    let spawn = Arc::new(move |work| drop(handle.spawn(work)));
    h.state_mut().app_mut().open_device_at(&ctx, &url, spawn, move |told| {
        *hears.borrow_mut() = Some(told.map_err(str::to_owned));
    });
    crate::keep::until(&mut h, "an answer about the device", |_| opened.borrow().is_some());
    let error = opened.borrow().clone().and_then(Result::err).expect("its firmware is older");
    assert!(error.contains("The firmware is older: update the firmware"), "{error}");
    assert!(!error.contains("one network client"), "{error}");
    crate::keep::until(&mut h, "the device's row", |h| h.query_by_label("versions differ").is_some());
    h.get_by_label(&error);
    h.get_by_label_contains("Messages: ").click();
    crate::keep::until(&mut h, "the warning", |h| {
        h.query_by_label_contains("did not open: the Devices page says why").is_some()
    });
    h.run_steps(10);
    h.get_by_label_contains("Messages: ").click();
    h.run_steps(10);

    update.send(()).expect("the device waits for it");
    is_updated.recv().expect("the device was updated");
    h.get_by_label("Connect").click();
    crate::keep::until(&mut h, "the updated device", |h| h.query_by_label("connected").is_some());
    assert!(h.query_by_label("versions differ").is_none());
    h.get_by_label_contains("Messages: ").click();
    crate::keep::until(&mut h, "the end of the warning", |h| h.query_by_label_contains("It is connected now").is_some());
    assert!(h.query_by_label_contains("the Devices page says why").is_none(), "the warning is over");
}
