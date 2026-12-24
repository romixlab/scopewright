//! The Record panel in the app's window (REC-21): layouts saved before it, and its header above a long list.

use crate::keep::until;
use crate::settled::TestSession;
use crate::ui::{Settled, app_laid, app_on, record_button};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use scopewright::pages::Page;
use std::sync::Arc;
use sw_devices::FakeHub;
use sw_fake_device::FakePortwright;
use ve_app::Layout;
use ve_app::prelude::Widget;

/// The audio input tile as earlier versions saved it.
const OLD_TILE: &str = r#"{"type":"AudioInWidget","role":"audio0"}"#;

fn is_open(h: &Harness<'static, Settled>) -> bool {
    h.query_by_label("Hide Record").is_some()
}

#[test]
fn a_layout_with_the_old_audio_input_tile_opens_the_record_panel_in_its_place() {
    let old = || -> Layout {
        let tile: Box<dyn Widget> = serde_json::from_str(OLD_TILE).expect("the saved tile reads");
        Layout::Widget(tile)
    };
    let mut h = app_laid(old);
    until(&mut h, "the panel opens", is_open);
    h.run_steps(4);
    let tiles = h.state().app().shell().widgets().filter_map(sw_audio_in_ui::old_tile_role).count();
    assert_eq!(tiles, 0, "the tile is closed");
    assert_eq!(h.state().app().page(), Page::Timeline);

    record_button(&h).click();
    until(&mut h, "the panel closes and stays closed", |h| !is_open(h));
    h.run_steps(8);
    assert!(!is_open(&h), "the tile asks once");
}

/// The shell scrolls a tool as a whole, so the panel takes the room it shows and scrolls its list itself.
#[test]
fn record_and_stop_stay_in_place_while_the_inputs_scroll() {
    let session = TestSession::new("roman", [1; 16]);
    let hub = FakeHub::new();
    hub.plug("portwright", "0A1B", Arc::new(FakePortwright::new()));
    session.commands().use_hub(Arc::new(hub));
    session.commands().mount("pw0", Arc::new(FakePortwright::new())).expect("pw0 is a role");
    let mut h = app_on(session);
    record_button(&h).click();
    until(&mut h, "the inputs are listed", |h| h.query_by_label("Record pw0 plug.current").is_some());
    let record = |h: &Harness<'static, Settled>| h.get_by_role_and_label(Role::Button, sw_record_ui::RECORD).rect();
    let row = |h: &Harness<'static, Settled>| h.get_by_label("Record pw0 plug.current").rect();
    let (header, first) = (record(&h), row(&h));

    h.event(egui::Event::PointerMoved(first.center()));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -400.0),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
    });
    h.run_steps(20);
    assert!(row(&h).top() < first.top(), "the list scrolled: {:?}, before {first:?}", row(&h));
    assert_eq!(record(&h), header, "Record stays");
}
