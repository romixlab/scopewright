//! What opens for an app that is about one device, such as a browser page (PLAT-6): the mock dongle
//! and the panels linked into the app.

use scopewright::session::Session;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_layouts_api::Layouts as _;
use sw_devices::FakeHub;
use sw_fake_device::FakePortwright;
use sw_panel_testkit::Bench;
use sw_panels::DEVICE_API;
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::CallContext;

/// The longest the views may take to open.
const WAIT_MAX: Duration = Duration::from_secs(20);

/// The dongle asked for is not the first listed, and has no view of the whole: its generic view opens, and each panel once, the one with live values last and
/// so in front.
#[test]
fn a_device_without_a_view_of_the_whole_opens_its_panels() {
    let dongle = Bench::start();
    let hub = Arc::new(FakeHub::new());
    hub.plug("portwright", "FFFF", Arc::new(FakePortwright::new()));
    let key = hub.plug("portwright", "0A1B", dongle.mock.api());
    let session = Session::new("roman", [1; 16]);
    let commands = session.commands();
    commands.use_hub(hub);
    commands.set_widget_kinds(sw_panels::widget_kinds().map(|known| known.kind.to_owned()));
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let mut opening = sw_devices_ui::open_device(&commands.clone().caller().promises(runtime), key);
    let end = Instant::now() + WAIT_MAX;
    while opening.is_waiting() {
        manual.settle();
        assert!(Instant::now() < end, "the views did not open");
        std::thread::sleep(Duration::from_millis(5));
    }
    let served = commands.clone().served();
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
        ("portwright-info", "device"),
        ("portwright-power", "plug"),
        ("portwright-pins", "sbu"),
        ("portwright-inputs", "inputs"),
        ("portwright-meter", "meter"),
    ];
    assert_eq!(shown, wanted.map(|(kind, path)| (kind.to_owned(), path.to_owned())));
}
