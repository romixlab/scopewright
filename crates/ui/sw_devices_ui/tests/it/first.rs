//! What opens for an app that is about one device, such as a browser page (PLAT-6): the mock dongle, with panels of
//! the test's own in place of the real ones.

use crate::session_on;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api::sw_layouts_api::Layouts as _;
use sw_devices::FakeHub;
use sw_panel_testkit::Bench;
use sw_panels::{DEVICE_API, TraitName, WidgetKind};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ve_widget::Widget;
use wire_weaver::CallContext;

/// The longest the views may take to open.
const WAIT_MAX: Duration = Duration::from_secs(20);

const fn of_portwright(name: &'static str) -> TraitName {
    TraitName { krate: "portwright_api", name }
}

/// No test draws one.
fn never_shown(_: Option<&WidgetSourceOwned>) -> Box<dyn Widget> {
    Box::new(sw_devices_ui::DevicesWidget::default())
}

inventory::submit! {
    WidgetKind { kind: "test-info", about: "", traits: &[of_portwright("Device")], spawn: never_shown }
}
inventory::submit! {
    WidgetKind { kind: "test-meter", about: "", traits: &[of_portwright("PowerMeter")], spawn: never_shown }
}
inventory::submit! {
    WidgetKind { kind: "test-power", about: "", traits: &[of_portwright("Plug"), of_portwright("Header")], spawn: never_shown }
}

/// The dongle has no view of the whole: its generic view opens, and each panel once, the one with live values last and
/// so in front.
#[test]
fn a_device_without_a_view_of_the_whole_opens_its_panels() {
    let dongle = Bench::start();
    let hub = Arc::new(FakeHub::new());
    hub.plug("portwright", "0A1B", dongle.mock.api());
    let commands = session_on(hub);
    let kinds = [DEVICE_API, "test-info", "test-meter", "test-power"];
    commands.set_widget_kinds(kinds.map(str::to_owned));
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let mut opening = sw_devices_ui::open_first(&commands.caller().promises(runtime));
    let end = Instant::now() + WAIT_MAX;
    while opening.is_waiting() {
        manual.settle();
        assert!(Instant::now() < end, "the views did not open");
        std::thread::sleep(Duration::from_millis(5));
    }
    let served = commands.served();
    let widgets = futures_lite::future::block_on(served.layouts().widgets(&CallContext::local())).expect("the layout");
    let shown: Vec<_> = widgets
        .into_inner()
        .into_iter()
        .map(|widget| {
            let path = sw_panels::device_source(widget.source.as_ref()).map(|on| on.path.as_str().to_owned());
            (widget.kind.as_str().to_owned(), path.unwrap_or_default())
        })
        .collect();
    let wanted = [
        (DEVICE_API, ""),
        ("test-info", "device"),
        ("test-power", "plug"),
        ("test-meter", "meter"),
    ];
    assert_eq!(shown, wanted.map(|(kind, path)| (kind.to_owned(), path.to_owned())));
}
