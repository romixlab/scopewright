//! The bottom bar's record button and transport (TL-286): both show on every page; the record button docks and closes
//! the Record panel, and playback runs on another page and beside a recording.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use scopewright::pages::Page;
use std::sync::Arc;
use sw_devices::FakeHub;
use sw_fake_device::FakePortwright;

use crate::open::{drop_at, over_lanes, sound, until};
use crate::settled::TestSession;
use crate::ui::{Settled, app_on, record_button};

const PLAY: &str = "Play";
const PAUSE: &str = "Pause";
/// The button in the header of the left panel's tool that hides it.
const HIDE: &str = "Hide Record";

/// The app with a fake Portwright plugged in and connected, on the Devices page.
fn connected() -> Harness<'static, Settled> {
    let session = TestSession::new("roman", [1; 16]);
    let hub = FakeHub::new();
    hub.plug("portwright", "0A1B", Arc::new(FakePortwright::new()));
    session.commands().use_hub(Arc::new(hub));
    let mut h = app_on(session);
    h.state_mut().app_mut().show_page(Page::Devices);
    h.run_steps(4);
    h.get_by_label("Connect").click();
    until(&mut h, "the device connects", |h| h.query_by_label("connected").is_some());
    h
}

/// Records the device's current from the Record panel, which stays open.
fn record(h: &mut Harness<'static, Settled>) {
    record_button(h).click();
    until(h, "the device's inputs listed", |h| h.query_by_label("Record portwright0 plug.current").is_some());
    h.get_by_label("Record portwright0 plug.current").click_accesskit();
    until(h, "the recording runs", |h| h.query_by_label(sw_timeline_ui::RECORDING).is_some());
}

/// The bar's button `name`.
fn button<'h>(h: &'h Harness<'static, Settled>, name: &'h str) -> egui_kittest::Node<'h> {
    h.get_by_role_and_label(Role::Button, name)
}

/// The record button and the transport stand in the same place whichever page shows, before the session holds
/// anything.
#[test]
fn the_record_button_and_the_transport_show_on_every_page() {
    let mut h = app_on(TestSession::new("roman", [1; 16]));
    let names = [
        PLAY,
        sw_timeline_ui::THROUGH,
        sw_timeline_ui::STOP,
        sw_timeline_ui::BACK,
        sw_timeline_ui::NEXT,
    ];
    let places = |h: &Harness<'static, Settled>| {
        let record = record_button(h).rect();
        let rest = names.map(|name| button(h, name).rect());
        assert!(rest.iter().all(|rect| rect.left() >= record.right()), "record stands first: {record:?}, {rest:?}");
        (record, rest)
    };
    let first = places(&h);
    for page in Page::ALL {
        h.state_mut().app_mut().show_page(page);
        h.run_steps(4);
        assert_eq!(places(&h), first, "{page:?}");
    }
}

/// The record button docks the Record panel in the left panel on any page, and closes it; so does the panel's own button.
#[test]
fn the_record_button_docks_the_record_panel_and_closes_it() {
    let mut h = app_on(TestSession::new("roman", [1; 16]));
    for page in Page::ALL {
        h.state_mut().app_mut().show_page(page);
        h.run_steps(4);
        record_button(&h).click();
        h.run_steps(4);
        let panel = h.get_by_label(sw_record_ui::NO_INPUT).rect();
        assert!(panel.right() < h.ctx.content_rect().center().x, "the panel stands at the left: {panel:?}");
        assert_eq!(h.state().app().page(), page, "the page stays");
        record_button(&h).click();
        h.run_steps(4);
        assert!(h.query_by_label(sw_record_ui::NO_INPUT).is_none(), "a second click closes it on {page:?}");
    }
    record_button(&h).click();
    h.run_steps(4);
    h.get_by_label(HIDE).click();
    h.run_steps(4);
    assert!(h.query_by_label(sw_record_ui::NO_INPUT).is_none());
}

/// While the session records the button says so, and playback of what the session holds runs beside it.
#[test]
fn the_button_tells_of_a_recording_and_playback_runs_beside_it() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = connected();
    h.state_mut().app_mut().show_page(Page::Timeline);
    h.run_steps(4);
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, sound(dir.path(), "tone.wav"));
    until(&mut h, "the track shows", |h| h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_none());
    record(&mut h);
    let records = |h: &Harness<'static, Settled>| h.state().app().session().commands().records();
    assert!(records(&h));

    button(&h, PLAY).click();
    until(&mut h, "the timeline plays", |h| h.query_by_label(PAUSE).is_some());
    assert!(records(&h), "the recording goes on");
    h.state_mut().app_mut().show_page(Page::Library);
    h.run_steps(4);
    button(&h, PAUSE).click();
    until(&mut h, "the bar pauses it from another page", |h| h.query_by_label(PLAY).is_some());
    button(&h, sw_timeline_ui::STOP).click();
    h.run_steps(4);
    assert!(records(&h), "stop ends playback alone");

    h.get_by_role_and_label(Role::Button, sw_record_ui::STOP).click();
    until(&mut h, "the recording ended", |h| h.query_by_label(sw_timeline_ui::RECORD).is_some());
    assert!(!records(&h));
}
